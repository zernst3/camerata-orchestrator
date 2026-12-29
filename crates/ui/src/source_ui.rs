//! The client source lifecycle surfaces: delete a client's code from this machine, fetch it back,
//! rescan only what changed, and the notes that explain what a deleted source disables.
//!
//! Pure decisions (which card state, when the delete button is enabled, the dialog's wording)
//! live in `camerata_ui_core::source` and are unit-tested there; this module is the Dioxus +
//! `rfd` + HTTP adapter around them (docs/design/2026-10-24_delete-and-refetch-client-source.md,
//! sections 6.6 to 6.9). The views are props-only (`DeleteSourceModalView`,
//! `RefetchDialogView`, `RecordBlock`) so they render in SSR tests with no server; the stateful
//! containers (`DangerZone`, `RefetchFlow`, `RescanChangesButton`, `DeletionRecordLink`) own the
//! signals and the BFF calls.
//!
//! Server contracts (all JSON; refusals are `{ ok:false, code, message }`):
//! - `GET  /api/projects/:id/source`
//! - `POST /api/projects/:id/repos/:repo/source/delete-preview`
//! - `POST /api/projects/:id/repos/:repo/source/delete`  body `{ confirm, include_uncommitted }`
//! - `GET  /api/projects/:id/source/records/:record/text`
//! - `POST /api/projects/:id/repos/:repo/source/remote`
//! - `POST /api/projects/:id/repos/:repo/source/refetch`  body `{ target }`
//! - `POST /api/projects/:id/repos/:repo/rescan-changes`

use camerata_api_types::rescan::{RescanRules, CHANGED_RULES_WITH_FINDINGS, NOTHING_CHANGED};
use camerata_ui::app_folder::{use_app_folder, use_app_folder_copy, AppFolder};
use camerata_ui_core::readiness::{scan_block_text, ScanBlock};
use camerata_ui_core::source::{
    confirm_enabled, delta_header_with_importers, refetch_options, RefetchChoice, SourceView,
    READ_IMPORTERS_HELP, READ_IMPORTERS_LABEL,
};
use dioxus::prelude::*;
use serde::Deserialize;

use crate::cockpit::{start_sent, to_its_end, AuditJob, AuditJobs, CockpitView};
use crate::readiness_gate::enc_repo;
use crate::toast::{push_toast, Toast, ToastKind};

// ── Wire types ────────────────────────────────────────────────────────────────

/// `GET /api/projects/:id/source`: every repo's source status plus the current inspection.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SourceListing {
    #[serde(default)]
    pub repos: Vec<SourceView>,
    #[serde(default)]
    pub inspection: Option<InspectionStamp>,
}

/// The slice of the latest inspection the dialogs need.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct InspectionStamp {
    #[serde(default)]
    pub finished_at: String,
}

/// One line of the deletion plan: what will be removed and how much of it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PlanLine {
    pub label: String,
    pub path: String,
    pub counts: String,
}

/// `delete-preview`'s plan, as the confirmation modal shows it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DeletePlanView {
    #[serde(default)]
    pub item_view: Vec<PlanLine>,
    #[serde(default)]
    pub total_summary: String,
    /// Uncommitted changes and unpushed commits, each worded for the amber banner. Non-empty
    /// means the extra tick is required.
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub method: String,
}

/// A refusal or failure from the server, in the server's own plain sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    /// The rule file a refusal on a rule library that did not load in full (#816) stopped on, for
    /// **Show**.
    pub rule_file: Option<crate::cockpit::RuleFileProblemView>,
    /// The inspection because of which another one was not started.
    pub running_job: Option<String>,
}

impl ApiError {
    fn network() -> Self {
        Self {
            code: "network".to_string(),
            message: "Could not reach the Camerata server.".to_string(),
            rule_file: None,
            running_job: None,
        }
    }

    fn unreadable() -> Self {
        Self {
            code: "unreadable".to_string(),
            message: "The server returned an unreadable response.".to_string(),
            rule_file: None,
            running_job: None,
        }
    }

    /// Read `{ code, message }` off a refusal body.
    fn from_body(body: &serde_json::Value, fallback: &str) -> Self {
        Self {
            code: body
                .get("code")
                .and_then(|c| c.as_str())
                .unwrap_or("error")
                .to_string(),
            message: body
                .get("message")
                .or_else(|| body.get("error"))
                .and_then(|m| m.as_str())
                .unwrap_or(fallback)
                .to_string(),
            rule_file: body
                .get("rule_file")
                .and_then(|f| serde_json::from_value(f.clone()).ok()),
            running_job: body["running_job"].as_str().map(str::to_string),
        }
    }
}

/// What a finished deletion hands back: the record to show, and a note when some location could
/// not be removed.
#[derive(Clone, Debug, PartialEq)]
pub struct DeleteDone {
    pub record_id: String,
    pub partial_message: Option<String>,
}

/// What the remote probe found.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteProbe {
    pub default_branch: Option<String>,
    pub head_sha: String,
}

/// What a re-fetch ended in.
#[derive(Clone, Debug, PartialEq)]
pub struct RefetchDone {
    /// GitHub now calls the repository this; the project still records the old name.
    pub renamed_to: Option<String>,
    /// The inspected commit was asked for but could not be served; the latest source was fetched.
    pub notice: Option<String>,
}

/// What "Rescan changes" ended in.
#[derive(Clone, Debug, PartialEq)]
pub enum RescanStarted {
    /// Nothing differs from the inspection; no job was started.
    NothingChanged,
    /// The code is the same but the rules are not, or could not be compared (#1635); no job was
    /// started.
    RulesDiffer(RescanRules),
    /// A delta job is running; `header` is the scan surface's wording for it and `rules` the
    /// server's sentence about the rules, when they changed too.
    Job {
        job_id: String,
        header: String,
        rules: Option<String>,
    },
}

// ── BFF calls ─────────────────────────────────────────────────────────────────

fn project_url(project_id: &str, tail: &str) -> String {
    format!("{}/api/projects/{}/{}", crate::bff_base(), project_id, tail)
}

fn repo_url(project_id: &str, repo: &str, tail: &str) -> String {
    project_url(project_id, &format!("repos/{}/{}", enc_repo(repo), tail))
}

/// Send a request and read the JSON body. `Ok` carries the body whatever `ok` says; the caller
/// decides what a refusal means for its call.
async fn call(request: reqwest::RequestBuilder) -> Result<serde_json::Value, ApiError> {
    let resp = request.send().await.map_err(|_| ApiError::network())?;
    resp.json().await.map_err(|_| ApiError::unreadable())
}

/// The same for what deletes, replaces or starts something: it names the data folder of the window
/// and waits for its own server.
async fn sent(
    folder: &AppFolder,
    request: reqwest::RequestBuilder,
) -> Result<serde_json::Value, ApiError> {
    read_answer(crate::server_line::sent(folder, request).await).await
}

async fn read_answer(
    answer: Result<reqwest::Response, String>,
) -> Result<serde_json::Value, ApiError> {
    let resp = answer.map_err(|why| ApiError {
        message: format!("No answer to this request: {why}"),
        ..ApiError::network()
    })?;
    resp.json().await.map_err(|_| ApiError::unreadable())
}

fn is_ok(body: &serde_json::Value) -> bool {
    body.get("ok").and_then(|b| b.as_bool()).unwrap_or(false)
}

/// `GET /api/projects/:id/source`; `None` on a transport failure or an unreadable body.
pub async fn fetch_source_listing(project_id: &str) -> Option<SourceListing> {
    let body = call(reqwest::Client::new().get(project_url(project_id, "source")))
        .await
        .ok()?;
    if !is_ok(&body) {
        return None;
    }
    serde_json::from_value(body).ok()
}

/// Run the deletion guard and get the plan, removing nothing.
pub async fn preview_delete(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
) -> Result<DeletePlanView, ApiError> {
    let request = reqwest::Client::new().post(repo_url(project_id, repo, "source/delete-preview"));
    let body = sent(folder, request).await?;
    if !is_ok(&body) {
        return Err(ApiError::from_body(
            &body,
            "The deletion could not be planned.",
        ));
    }
    body.get("plan")
        .cloned()
        .and_then(|p| serde_json::from_value(p).ok())
        .ok_or_else(ApiError::unreadable)
}

/// Delete the source. `confirm` is the text the operator typed; the server compares it to the
/// repo name itself, so the button gate in the UI is a convenience, never the guard.
pub async fn delete_source(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    confirm: &str,
    include_uncommitted: bool,
) -> Result<DeleteDone, ApiError> {
    let body = sent(
        folder,
        reqwest::Client::new()
            .post(repo_url(project_id, repo, "source/delete"))
            .json(&serde_json::json!({
                "confirm": confirm,
                "include_uncommitted": include_uncommitted,
            })),
    )
    .await?;
    let record_id = body
        .get("record")
        .and_then(|r| r.get("id"))
        .and_then(|i| i.as_str())
        .map(str::to_string);
    match (is_ok(&body), record_id) {
        (true, Some(record_id)) => Ok(DeleteDone {
            record_id,
            partial_message: None,
        }),
        // A partial deletion still wrote its record: the record is the truth, show it.
        (false, Some(record_id))
            if body.get("code").and_then(|c| c.as_str()) == Some("partial") =>
        {
            Ok(DeleteDone {
                record_id,
                partial_message: body
                    .get("message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string),
            })
        }
        _ => Err(ApiError::from_body(&body, "The deletion was refused.")),
    }
}

/// One deletion record as the plain text the client receives.
pub async fn fetch_record_text(project_id: &str, record_id: &str) -> Option<String> {
    let resp = reqwest::get(project_url(
        project_id,
        &format!("source/records/{record_id}/text"),
    ))
    .await
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.text().await.ok()
}

/// Ask the remote for its default branch and head (for the re-fetch dialog).
pub async fn probe_remote(project_id: &str, repo: &str) -> Result<RemoteProbe, ApiError> {
    let body =
        call(reqwest::Client::new().post(repo_url(project_id, repo, "source/remote"))).await?;
    if !is_ok(&body) {
        return Err(ApiError::from_body(&body, "GitHub could not be reached."));
    }
    let head_sha = body
        .get("head_sha")
        .and_then(|s| s.as_str())
        .ok_or_else(ApiError::unreadable)?
        .to_string();
    Ok(RemoteProbe {
        default_branch: body
            .get("default_branch")
            .and_then(|s| s.as_str())
            .map(str::to_string),
        head_sha,
    })
}

/// Clone the repo back. `inspected_sha` is only read for [`RefetchChoice::Inspected`].
pub async fn refetch_source(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    choice: RefetchChoice,
    inspected_sha: Option<&str>,
) -> Result<RefetchDone, ApiError> {
    let target = match (choice, inspected_sha) {
        (RefetchChoice::Inspected, Some(sha)) => {
            serde_json::json!({ "kind": "commit", "sha": sha })
        }
        _ => serde_json::json!({ "kind": "latest" }),
    };
    let body = sent(
        folder,
        reqwest::Client::new()
            .post(repo_url(project_id, repo, "source/refetch"))
            .json(&serde_json::json!({ "target": target })),
    )
    .await?;
    let renamed_to = body
        .get("renamed_to")
        .and_then(|r| r.as_str())
        .map(str::to_string);
    if is_ok(&body) {
        return Ok(RefetchDone {
            renamed_to,
            notice: None,
        });
    }
    // The latest source IS in place; only the requested commit was unavailable.
    if body.get("code").and_then(|c| c.as_str()) == Some("commit_not_on_remote") {
        return Ok(RefetchDone {
            renamed_to,
            notice: body
                .get("message")
                .and_then(|m| m.as_str())
                .map(str::to_string),
        });
    }
    Err(ApiError::from_body(&body, "The re-fetch failed."))
}

/// The `data-control` mark of the **Rescan changes** button, for the click tests.
pub const CTRL_RESCAN_CHANGES: &str = "rescan-changes";

/// What **Rescan changes** does, on the button.
pub const RESCAN_HELP: &str = "Starts an inspection of the files that changed since the last one \
    and keeps the findings of the others. If the rules, the AI model or a setting changed too, it \
    may read every file again. If nothing changed, it starts nothing.";

/// The `data-control` mark of **Run a full inspection** under a rescan's answer about the rules
/// (#1635).
pub const CTRL_RUN_FULL_INSPECTION: &str = "run-full-inspection";

/// The `code` a refusal on a rule library that did not load in full carries (#816).
pub const RULE_LIBRARY_REFUSAL_CODE: &str = "rule_library_not_loaded";

/// The `data-control` mark of the **Also read files that import a changed file** check box beside
/// **Rescan changes** on the Workspace card (#791).
pub const CTRL_READ_IMPORTERS: &str = "read-importers";

/// The button in a unit that checks its fixes in `repo`.
pub(crate) fn unit_rescan_label(repo: &str) -> String {
    format!("Rescan changes for {repo}")
}

/// Start the delta retest of everything that changed since the inspection, reading the changed
/// files only. A Fix verification (the unit's retest) calls this: it never widens its scope.
pub async fn rescan_changes(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
) -> Result<RescanStarted, ApiError> {
    let button = unit_rescan_label(repo);
    rescan_request(folder, project_id, repo, serde_json::json!({}), &button).await
}

/// The Workspace card's **Rescan changes**, with its **Also read files that import a changed
/// file** setting (#791).
pub async fn rescan_changes_with(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    read_importers: bool,
) -> Result<RescanStarted, ApiError> {
    rescan_request(
        folder,
        project_id,
        repo,
        serde_json::json!({ "read_importers": read_importers }),
        "Rescan changes",
    )
    .await
}

/// Start a rescan as an inspection of this window: the project counts as busy from the press on, and
/// the job is kept in `jobs`, also when the screen that asked is left before the answer, and so is
/// the one because of which the rescan is refused. `read_importers` is the box of the Workspace
/// card, `None` for a unit's retest, which has none.
pub(crate) async fn rescan_kept(
    jobs: Option<AuditJobs>,
    folder: AppFolder,
    project_id: String,
    repo: String,
    read_importers: Option<bool>,
) -> Result<RescanStarted, ApiError> {
    let of = project_id.clone();
    let start = async move {
        let started = match read_importers {
            Some(read) => rescan_changes_with(&folder, &project_id, &repo, read).await,
            None => rescan_changes(&folder, &project_id, &repo).await,
        };
        let id = match &started {
            Ok(RescanStarted::Job { job_id, .. }) => Some(job_id),
            Ok(_) => None,
            Err(refused) => refused.running_job.as_ref(),
        };
        if let (Some(jobs), Some(id)) = (jobs, id) {
            jobs.keep(AuditJob::new(&folder, &project_id, id));
        }
        started
    };
    match jobs {
        Some(jobs) => jobs.starting(of, start).await,
        None => to_its_end(start).await,
    }
}

async fn rescan_request(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    request: serde_json::Value,
    button: &str,
) -> Result<RescanStarted, ApiError> {
    let request = reqwest::Client::new()
        .post(repo_url(project_id, repo, "rescan-changes"))
        .json(&request);
    let body = read_answer(start_sent(folder, request, &[button]).await).await?;
    if !is_ok(&body) {
        return Err(ApiError::from_body(&body, "The rescan could not start."));
    }
    if body
        .get("nothing_changed")
        .and_then(|b| b.as_bool())
        .unwrap_or(false)
    {
        return Ok(RescanStarted::NothingChanged);
    }
    // #1635: an answer about the rules that does not read is an error, never passed over.
    let rules: Option<RescanRules> = body
        .get("rules")
        .filter(|r| !r.is_null())
        .map(|r| serde_json::from_value(r.clone()).map_err(|_| ApiError::unreadable()))
        .transpose()?;
    let rules = match rules {
        Some(rules) if body.get("job_id").is_none_or(|j| j.is_null()) => {
            return Ok(RescanStarted::RulesDiffer(rules));
        }
        rules => rules.map(|r| r.message),
    };
    let job_id = body
        .get("job_id")
        .and_then(|j| j.as_str())
        .ok_or_else(ApiError::unreadable)?
        .to_string();
    let from = body.get("from_sha").and_then(|s| s.as_str()).unwrap_or("");
    // #791: a ticked rescan names what it also read; the counts are the server's.
    let importers = body
        .get("importers")
        .filter(|i| !i.is_null())
        .map(|i| {
            let count = |key: &str| i.get(key).and_then(|n| n.as_u64());
            count("files")
                .zip(count("lines"))
                .ok_or_else(ApiError::unreadable)
        })
        .transpose()?;
    let header = delta_header_with_importers(
        from,
        body.get("commits_newer").and_then(|c| c.as_u64()),
        body.get("changed_files")
            .and_then(|c| c.as_u64())
            .unwrap_or(0),
        importers,
    );
    Ok(RescanStarted::Job {
        job_id,
        header,
        rules,
    })
}

// ── Clipboard and file helpers ────────────────────────────────────────────────

#[cfg(test)]
use camerata_ui::platform::copy_script;

/// Copy `text` to the clipboard; `true` when something took it.
pub(crate) async fn copy_to_clipboard(text: &str) -> bool {
    camerata_ui::platform::current().copy_text(text).await
}

/// Save `text` through the save dialog; `Ok(false)` when the operator cancelled.
async fn save_text(file_name: &str, text: &str) -> Result<bool, ()> {
    use camerata_ui::platform::SaveOutcome;
    match camerata_ui::platform::current()
        .save_file(file_name, text.as_bytes())
        .await
    {
        SaveOutcome::Saved => Ok(true),
        SaveOutcome::Failed => Err(()),
        SaveOutcome::Cancelled => Ok(false),
    }
}

/// Toast context with a private fallback so the containers render in tests with no app shell.
fn use_toasts() -> Signal<Vec<Toast>> {
    let fallback = use_signal(Vec::<Toast>::new);
    try_consume_context::<Signal<Vec<Toast>>>().unwrap_or(fallback)
}

/// Copy and save the record through the shared helpers, reporting by toast.
fn record_actions(
    toasts: Signal<Vec<Toast>>,
    record_id: String,
    text: String,
) -> (impl FnMut(()) + 'static, impl FnMut(()) + 'static) {
    let copy_text = text.clone();
    let copy = move |()| {
        let text = copy_text.clone();
        spawn(async move {
            if copy_to_clipboard(&text).await {
                push_toast(toasts, ToastKind::Info, "Copied the deletion record.");
            } else {
                push_toast(
                    toasts,
                    ToastKind::Error,
                    "Could not copy the record. Use Save record as .txt instead.",
                );
            }
        });
    };
    let save = move |()| {
        let (name, text) = (format!("{record_id}.txt"), text.clone());
        spawn(async move {
            match save_text(&name, &text).await {
                Ok(true) => push_toast(toasts, ToastKind::Info, format!("Saved {name}.")),
                Ok(false) => {}
                Err(()) => push_toast(toasts, ToastKind::Error, "Could not save the record."),
            }
        });
    };
    (copy, save)
}

// ── Navigation helpers ────────────────────────────────────────────────────────

/// Jump to another cockpit tab; a no-op outside the cockpit (tests).
fn go_to(view: Option<Signal<CockpitView>>, target: CockpitView) {
    if let Some(mut view) = view {
        view.set(target);
    }
}

// ── Record block (shared by the delete result and "View deletion record") ─────

/// The deletion record as text, with Copy and Save.
#[component]
pub fn RecordBlock(text: String, on_copy: EventHandler<()>, on_save: EventHandler<()>) -> Element {
    rsx! {
        div { class: "src-record",
            pre { class: "src-record-text", "{text}" }
            div { class: "src-record-actions",
                button { class: "btn-edit-sm", onclick: move |_| on_copy.call(()), "Copy record" }
                button { class: "btn-edit-sm", onclick: move |_| on_save.call(()), "Save record as .txt" }
            }
        }
    }
}

// ── Delete modal (props-only) ─────────────────────────────────────────────────

/// The "Delete <repo> from this machine" modal: plan, warnings, typed confirmation, result.
///
/// `plan` is `None` while the preview runs. `result` is `Some(record text)` once the deletion
/// ran; the modal then shows the record instead of the form. `refusal` is the server's sentence
/// for a refused preview or delete (red, nothing else changes).
#[component]
pub fn DeleteSourceModalView(
    repo: String,
    plan: Option<DeletePlanView>,
    typed: String,
    ticked: bool,
    busy: bool,
    refusal: Option<String>,
    result: Option<String>,
    result_note: Option<String>,
    on_typed: EventHandler<String>,
    on_tick: EventHandler<bool>,
    on_confirm: EventHandler<()>,
    on_cancel: EventHandler<()>,
    on_done: EventHandler<()>,
    on_copy: EventHandler<()>,
    on_save: EventHandler<()>,
) -> Element {
    let warnings_present = plan.as_ref().is_some_and(|p| !p.warnings.is_empty());
    let enabled = plan.is_some() && confirm_enabled(&typed, &repo, warnings_present, ticked);
    rsx! {
        div { class: "rule-modal-overlay",
            div { class: "rule-modal src-modal", onclick: move |e| e.stop_propagation(),
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "Delete {repo} from this machine" }
                    if result.is_none() {
                        button {
                            class: "rule-modal-close",
                            disabled: busy,
                            onclick: move |_| on_cancel.call(()),
                            "\u{2715}"
                        }
                    }
                }
                if let Some(text) = result {
                    p { class: "rule-modal-detail",
                        "The source code was removed from this machine. Keep this record as your proof."
                    }
                    if let Some(note) = result_note {
                        p { class: "src-refusal", "{note}" }
                    }
                    RecordBlock { text, on_copy, on_save }
                    div { class: "src-modal-foot",
                        button { class: "btn-run", onclick: move |_| on_done.call(()), "Done" }
                    }
                } else {
                    match plan {
                        None => rsx! {
                            if refusal.is_none() {
                                p { class: "rule-modal-detail", "Checking what will be removed\u{2026}" }
                            }
                        },
                        Some(plan) => rsx! {
                            p { class: "rule-modal-detail",
                                "Camerata will remove the checkout and every other copy of this repository's code it holds on this machine. Your chat conversations about its findings go too, because an answer can quote the code. Findings, reports and exports stay."
                            }
                            ul { class: "src-plan",
                                for line in plan.item_view.iter() {
                                    li { key: "{line.label}{line.path}",
                                        span { class: "src-plan-label", "{line.label}" }
                                        span { class: "src-plan-path", "{line.path}" }
                                        span { class: "src-plan-counts", "{line.counts}" }
                                    }
                                }
                            }
                            p { class: "src-plan-total", "Total: {plan.total_summary}" }
                            for w in plan.warnings.iter() {
                                p { key: "{w}", class: "src-warning", "{w}" }
                            }
                            if warnings_present {
                                label { class: "src-tick",
                                    input {
                                        r#type: "checkbox",
                                        checked: ticked,
                                        disabled: busy,
                                        onchange: move |e| on_tick.call(e.checked()),
                                    }
                                    span { "Delete uncommitted work too" }
                                }
                            }
                            if !plan.method.is_empty() {
                                p { class: "src-method", "{plan.method}" }
                            }
                            label { class: "src-confirm-label",
                                "Type "
                                code { "{repo}" }
                                " to confirm"
                            }
                            input {
                                class: "addressee-input src-confirm-input",
                                placeholder: "{repo}",
                                value: "{typed}",
                                disabled: busy,
                                oninput: move |e| on_typed.call(e.value()),
                            }
                        },
                    }
                    if let Some(message) = refusal {
                        p { class: "src-refusal", "{message}" }
                    }
                    div { class: "src-modal-foot",
                        button {
                            class: "btn-edit-sm",
                            disabled: busy,
                            onclick: move |_| on_cancel.call(()),
                            "Cancel"
                        }
                        button {
                            class: "btn-solid-danger",
                            disabled: !enabled || busy,
                            onclick: move |_| on_confirm.call(()),
                            if busy { "Deleting\u{2026}" } else { "Delete source code" }
                        }
                    }
                }
            }
        }
    }
}

/// The collapsed "Danger zone" of a card whose source is on disk, and the modal it opens.
#[component]
pub fn DangerZone(project_id: String, repo: String, on_changed: EventHandler<()>) -> Element {
    let folder = use_app_folder();
    let toasts = use_toasts();
    let chats = crate::chat::use_row_chat_marks();
    let mut open = use_signal(|| false);
    let mut plan = use_signal(|| Option::<DeletePlanView>::None);
    let mut typed = use_signal(String::new);
    let mut ticked = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut refusal = use_signal(|| Option::<String>::None);
    let mut result = use_signal(|| Option::<(String, String)>::None); // (record id, text)
    let mut result_note = use_signal(|| Option::<String>::None);

    let start_preview = {
        let (folder, pid, rp) = (folder.clone(), project_id.clone(), repo.clone());
        move |_| {
            let (folder, pid, rp) = (folder.clone(), pid.clone(), rp.clone());
            plan.set(None);
            typed.set(String::new());
            ticked.set(false);
            refusal.set(None);
            result.set(None);
            result_note.set(None);
            open.set(true);
            spawn(async move {
                match preview_delete(&folder, &pid, &rp).await {
                    Ok(p) => plan.set(Some(p)),
                    Err(e) => refusal.set(Some(e.message)),
                }
            });
        }
    };

    let confirm = {
        let (pid, rp) = (project_id, repo.clone());
        move |()| {
            let folder = folder.clone();
            let (pid, rp, text, include) = (pid.clone(), rp.clone(), typed(), ticked());
            busy.set(true);
            refusal.set(None);
            spawn(async move {
                match delete_source(&folder, &pid, &rp, &text, include).await {
                    Ok(done) => {
                        let record = fetch_record_text(&pid, &done.record_id)
                            .await
                            .unwrap_or_else(|| {
                                format!(
                                    "The record {} was written, but could not be read back.",
                                    done.record_id
                                )
                            });
                        result_note.set(done.partial_message);
                        result.set(Some((done.record_id, record)));
                        busy.set(false);
                        chats.source_deleted(&pid, &rp).await;
                    }
                    Err(e) => refusal.set(Some(e.message)),
                }
                busy.set(false);
            });
        }
    };

    let (record_id, record_text) = result().unwrap_or_default();
    let (copy, save) = record_actions(toasts, record_id, record_text.clone());
    let finished = result().is_some();

    rsx! {
        details { class: "ws-danger",
            summary { class: "ws-danger-summary", "Danger zone" }
            p { class: "ws-danger-text",
                "Removes the checkout and every other copy Camerata holds, with your chat conversations about its findings. Findings and exports stay."
            }
            button { class: "btn-danger-outline", onclick: start_preview, "Delete source code from this machine" }
        }
        if open() {
            DeleteSourceModalView {
                repo,
                plan: plan(),
                typed: typed(),
                ticked: ticked(),
                busy: busy(),
                refusal: refusal(),
                result: finished.then_some(record_text),
                result_note: result_note(),
                on_typed: move |v| typed.set(v),
                on_tick: move |v| ticked.set(v),
                on_confirm: confirm,
                on_cancel: move |_| {
                    open.set(false);
                    if finished {
                        on_changed.call(());
                    }
                },
                on_done: move |_| {
                    open.set(false);
                    on_changed.call(());
                },
                on_copy: copy,
                on_save: save,
            }
        }
    }
}

// ── Re-fetch dialog ───────────────────────────────────────────────────────────

/// Where the re-fetch dialog is in asking GitHub what is there.
#[derive(Clone, Debug, PartialEq)]
pub enum ProbeState {
    Loading,
    Ready(RemoteProbe),
    Failed(ApiError),
}

/// The re-fetch dialog: latest source or exactly the inspected commit, and where it lands.
#[component]
pub fn RefetchDialogView(
    repo: String,
    destination: String,
    probe: ProbeState,
    inspected_sha: Option<String>,
    inspected_at: Option<String>,
    choice: RefetchChoice,
    busy: bool,
    error: Option<String>,
    on_choice: EventHandler<RefetchChoice>,
    on_retry: EventHandler<()>,
    on_add_token: EventHandler<()>,
    on_confirm: EventHandler<()>,
    on_cancel: EventHandler<()>,
) -> Element {
    let ready = matches!(probe, ProbeState::Ready(_));
    rsx! {
        div { class: "rule-modal-overlay",
            div { class: "rule-modal src-modal", onclick: move |e| e.stop_propagation(),
                div { class: "rule-modal-head",
                    span { class: "rule-modal-id", "Re-fetch {repo}" }
                    button {
                        class: "rule-modal-close",
                        disabled: busy,
                        onclick: move |_| on_cancel.call(()),
                        "\u{2715}"
                    }
                }
                match probe {
                    ProbeState::Loading => rsx! {
                        p { class: "rule-modal-detail", "Checking GitHub\u{2026}" }
                    },
                    ProbeState::Failed(e) => rsx! {
                        p { class: "src-refusal", "{e.message}" }
                        div { class: "src-modal-foot",
                            if e.code == "no_token" {
                                button { class: "btn-edit-sm", onclick: move |_| on_add_token.call(()), "Add a token" }
                            }
                            button { class: "btn-edit-sm", onclick: move |_| on_retry.call(()), "Retry" }
                        }
                    },
                    ProbeState::Ready(remote) => {
                        let options = refetch_options(
                            remote.default_branch.as_deref(),
                            &remote.head_sha,
                            inspected_sha.as_deref(),
                            inspected_at.as_deref(),
                        );
                        rsx! {
                            label { class: "src-radio",
                                input {
                                    r#type: "radio",
                                    name: "refetch-choice",
                                    checked: choice == RefetchChoice::Latest,
                                    disabled: busy,
                                    onchange: move |_| on_choice.call(RefetchChoice::Latest),
                                }
                                span { "{options.latest_label}" }
                            }
                            if let Some(label) = options.inspected_label.clone() {
                                label { class: "src-radio",
                                    input {
                                        r#type: "radio",
                                        name: "refetch-choice",
                                        checked: choice == RefetchChoice::Inspected,
                                        disabled: busy,
                                        onchange: move |_| on_choice.call(RefetchChoice::Inspected),
                                    }
                                    span { "{label}" }
                                }
                                p { class: "src-method", "{options.inspected_hint}" }
                            }
                        }
                    }
                }
                p { class: "src-destination", "Into {destination}" }
                if let Some(message) = error {
                    p { class: "src-refusal", "{message}" }
                }
                div { class: "src-modal-foot",
                    button {
                        class: "btn-edit-sm",
                        disabled: busy,
                        onclick: move |_| on_cancel.call(()),
                        "Cancel"
                    }
                    button {
                        class: "btn-run",
                        disabled: !ready || busy,
                        onclick: move |_| on_confirm.call(()),
                        if busy { "Cloning\u{2026}" } else { "Re-fetch" }
                    }
                }
            }
        }
    }
}

/// The "Re-fetch source" primary button of a deleted card and its dialog.
#[component]
pub fn RefetchFlow(
    project_id: String,
    repo: String,
    destination: String,
    inspected_sha: Option<String>,
    inspected_at: Option<String>,
    on_done: EventHandler<RefetchDone>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let nav = try_consume_context::<Signal<CockpitView>>();
    let mut open = use_signal(|| false);
    let mut probe = use_signal(|| ProbeState::Loading);
    let mut choice = use_signal(|| RefetchChoice::Latest);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);

    let mut run_probe = {
        let (pid, rp) = (project_id.clone(), repo.clone());
        move || {
            let (pid, rp) = (pid.clone(), rp.clone());
            probe.set(ProbeState::Loading);
            spawn(async move {
                probe.set(match probe_remote(&pid, &rp).await {
                    Ok(found) => ProbeState::Ready(found),
                    Err(e) => ProbeState::Failed(e),
                });
            });
        }
    };

    let open_dialog = {
        let mut run_probe = run_probe.clone();
        move |_| {
            choice.set(RefetchChoice::Latest);
            error.set(None);
            open.set(true);
            run_probe();
        }
    };

    let confirm = {
        let (pid, rp, sha) = (project_id, repo.clone(), inspected_sha.clone());
        move |()| {
            let (pid, rp, sha, picked) = (pid.clone(), rp.clone(), sha.clone(), choice());
            busy.set(true);
            error.set(None);
            spawn(async move {
                match refetch_source(&app_folder(), &pid, &rp, picked, sha.as_deref()).await {
                    Ok(done) => {
                        open.set(false);
                        on_done.call(done);
                    }
                    Err(e) => error.set(Some(e.message)),
                }
                busy.set(false);
            });
        }
    };

    rsx! {
        button { class: "btn-run", onclick: open_dialog, "Re-fetch source" }
        if open() {
            RefetchDialogView {
                repo,
                destination,
                probe: probe(),
                inspected_sha,
                inspected_at,
                choice: choice(),
                busy: busy(),
                error: error(),
                on_choice: move |c| choice.set(c),
                on_retry: move |_| run_probe(),
                on_add_token: move |_| {
                    open.set(false);
                    go_to(nav, CockpitView::Credentials);
                },
                on_confirm: confirm,
                on_cancel: move |_| open.set(false),
            }
        }
    }
}

// ── Finish deleting ───────────────────────────────────────────────────────────

/// "Finish deleting" on the card of a repo whose source is gone but whose deletion left Claude
/// Code session files, a session list or a saved run behind (#889), or the chat conversations: the
/// first delete keeps the lists until every session they name is clear, and asking again finishes
/// it. It asks for the repo's name, as the first delete did, and sends the same delete; the server
/// then plans only what was left, never a checkout.
#[component]
pub fn FinishDeleting(
    project_id: String,
    repo: String,
    /// Called with the result line once the rest is removed, so the card can reload and keep the
    /// line (this control is gone then).
    on_done: EventHandler<String>,
) -> Element {
    let folder = use_app_folder();
    let mut confirming = use_signal(|| false);
    let mut typed = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut result = use_signal(|| Option::<Result<String, String>>::None);
    let chats = crate::chat::use_row_chat_marks();
    let finished = matches!(result(), Some(Ok(_)));

    let confirm = {
        let (pid, rp) = (project_id, repo.clone());
        move |_| {
            let folder = folder.clone();
            let (pid, rp, text) = (pid.clone(), rp.clone(), typed());
            // The button is disabled until the name matches; the handler holds the same line.
            if text != rp || busy() {
                return;
            }
            busy.set(true);
            spawn(async move {
                let answer = delete_source(&folder, &pid, &rp, &text, false).await;
                // A refusal deleted nothing: what is only in the chat stays there.
                let deleted = answer.is_ok();
                let outcome =
                    match answer {
                        Ok(done) => match done.partial_message {
                            None => Ok("What the first delete left was removed from this machine."
                                .to_string()),
                            Some(why) => Err(why),
                        },
                        Err(e) => Err(e.message),
                    };
                if outcome.is_ok() {
                    confirming.set(false);
                }
                let line = outcome.clone();
                result.set(Some(outcome));
                busy.set(false);
                if deleted {
                    chats.source_deleted(&pid, &rp).await;
                }
                if let Ok(line) = line {
                    on_done.call(line);
                }
            });
        }
    };
    let name_matches = typed() == repo;
    // Marks the tests find the controls by (dynamic, so they reach the mutation stream).
    let (fd_open, fd_name, fd_confirm) = ("fd-open", "fd-name", "fd-confirm");

    rsx! {
        div { class: "finish-deleting",
            if !finished && !confirming() {
                button {
                    class: "btn-danger-outline finish-deleting-button",
                    "data-test": fd_open,
                    r#type: "button",
                    onclick: move |_| {
                        result.set(None);
                        confirming.set(true);
                    },
                    "Finish deleting"
                }
            }
            if confirming() && !finished {
                p { class: "onboard-gate-b finish-deleting-confirm",
                    "The source code is already gone, but the first delete could not remove every Claude Code session file or chat conversation. Camerata will remove the rest, because they can hold the client's source. Type the repository name to confirm."
                }
                input {
                    class: "addressee-input finish-deleting-input",
                    "data-test": fd_name,
                    placeholder: "{repo}",
                    value: "{typed}",
                    disabled: busy(),
                    oninput: move |e| typed.set(e.value()),
                }
                button {
                    class: "btn-edit-sm",
                    r#type: "button",
                    disabled: busy(),
                    onclick: move |_| confirming.set(false),
                    "Cancel"
                }
                button {
                    class: "btn-solid-danger finish-deleting-confirm-button",
                    "data-test": fd_confirm,
                    r#type: "button",
                    disabled: busy() || !name_matches,
                    onclick: confirm,
                    if busy() { "Deleting\u{2026}" } else { "Finish deleting" }
                }
            }
            match result() {
                Some(Ok(line)) => rsx! {
                    p { class: "onboard-gate-hint finish-deleting-result", "{line}" }
                },
                Some(Err(why)) => rsx! {
                    p { class: "src-refusal finish-deleting-refusal", "{why}" }
                },
                None => rsx! {},
            }
        }
    }
}

// ── Deletion record link ──────────────────────────────────────────────────────

/// "View deletion record": opens the record's text in a modal with Copy and Save.
#[component]
pub fn DeletionRecordLink(project_id: String, record_id: String) -> Element {
    let toasts = use_toasts();
    let mut open = use_signal(|| false);
    let mut text = use_signal(|| Option::<String>::None);
    let mut failed = use_signal(|| false);

    let show = {
        let (pid, rid) = (project_id, record_id.clone());
        move |_| {
            let (pid, rid) = (pid.clone(), rid.clone());
            open.set(true);
            failed.set(false);
            spawn(async move {
                match fetch_record_text(&pid, &rid).await {
                    Some(t) => text.set(Some(t)),
                    None => failed.set(true),
                }
            });
        }
    };
    let shown = text().unwrap_or_default();
    let (copy, save) = record_actions(toasts, record_id, shown.clone());

    rsx! {
        button { class: "btn-edit-sm", onclick: show, "View deletion record" }
        if open() {
            div { class: "rule-modal-overlay", onclick: move |_| open.set(false),
                div { class: "rule-modal src-modal", onclick: move |e| e.stop_propagation(),
                    div { class: "rule-modal-head",
                        span { class: "rule-modal-id", "Deletion record" }
                        button { class: "rule-modal-close", onclick: move |_| open.set(false), "\u{2715}" }
                    }
                    if failed() {
                        p { class: "src-refusal", "The record could not be loaded." }
                    } else if text().is_none() {
                        p { class: "rule-modal-detail", "Loading\u{2026}" }
                    } else {
                        RecordBlock { text: shown, on_copy: copy, on_save: save }
                    }
                }
            }
        }
    }
}

// ── Rescan changes ────────────────────────────────────────────────────────────

/// The primary action of a card whose source is newer than the inspection: retest only what
/// changed. On start the job is handed to the Onboard review (the same poller every audit job
/// uses) and the cockpit switches there. Beside it, **Also read files that import a changed file**
/// (#791), off on every mount: ticked, the request asks the server to read those files too.
#[component]
pub fn RescanChangesButton(project_id: String, repo: String) -> Element {
    let toasts = use_toasts();
    let nav = try_consume_context::<Signal<CockpitView>>();
    let jobs = try_consume_context::<AuditJobs>();
    let app_folder = use_app_folder_copy();
    let mut busy = use_signal(|| false);
    let mut read_importers = use_signal(|| false);
    // The refusal of the last press when the rule library did not load in full (#816): the same
    // sentence and the same Show as the pre-flight, inline (a toast cannot hold a link).
    let mut refused = use_signal(|| Option::<ApiError>::None);
    // The last press's answer when only the rules changed (#1635), inline for the same reason.
    let mut rules_answer = use_signal(|| Option::<RescanRules>::None);
    let starting = {
        let project_id = project_id.clone();
        move || busy() || jobs.is_some_and(|jobs| jobs.is_starting(Some(&project_id)))
    };
    rsx! {
        RescanControls {
            busy: starting(),
            read_importers: read_importers(),
            refused: refused(),
            rules: rules_answer(),
            on_read_importers: move |_| read_importers.toggle(),
            on_rescan: move |_| {
                // A second press that lands before the button is drawn as busy starts nothing.
                if starting() {
                    return;
                }
                let (pid, rp) = (project_id.clone(), repo.clone());
                busy.set(true);
                refused.set(None);
                rules_answer.set(None);
                spawn(async move {
                    // The rescan starts an audit job (model work): hold the Bombe while it starts.
                    // The job itself is polled by the scan screen, which holds its own guard.
                    let _guard = crate::loading::LoadingGuard::new();
                    let read_importers = Some(read_importers());
                    match rescan_kept(jobs, app_folder(), pid, rp, read_importers).await {
                        Ok(RescanStarted::NothingChanged) => push_toast(
                            toasts,
                            ToastKind::Info,
                            NOTHING_CHANGED,
                        ),
                        Ok(RescanStarted::RulesDiffer(rules)) => rules_answer.set(Some(rules)),
                        Ok(RescanStarted::Job { header, rules, .. }) => {
                            push_toast(toasts, ToastKind::Info, header);
                            if let Some(rules) = rules {
                                push_toast(toasts, ToastKind::Info, rules);
                            }
                            go_to(nav, CockpitView::Onboard);
                        }
                        Err(e) if e.code == RULE_LIBRARY_REFUSAL_CODE => refused.set(Some(e)),
                        Err(e) => {
                            push_toast(toasts, ToastKind::Error, e.message);
                            // It is on the Inspection screen, with its Stop.
                            if e.running_job.is_some() {
                                go_to(nav, CockpitView::Onboard);
                            }
                        }
                    }
                    busy.set(false);
                });
            },
        }
    }
}

/// What **Rescan changes** draws, from props alone: the button, the box beside it and the last
/// press's answer under them.
#[component]
pub fn RescanControls(
    busy: bool,
    read_importers: bool,
    refused: Option<ApiError>,
    rules: Option<RescanRules>,
    on_read_importers: EventHandler<()>,
    on_rescan: EventHandler<()>,
) -> Element {
    rsx! {
        button {
            class: "btn-run",
            "data-control": CTRL_RESCAN_CHANGES,
            disabled: busy,
            title: RESCAN_HELP,
            onclick: move |_| on_rescan.call(()),
            if busy { "Starting\u{2026}" } else { "Rescan changes" }
        }
        label { class: "audit-thorough-toggle rescan-read-importers", title: READ_IMPORTERS_HELP,
            input {
                r#type: "checkbox",
                "data-control": CTRL_READ_IMPORTERS,
                checked: read_importers,
                disabled: busy,
                "aria-description": READ_IMPORTERS_HELP,
                onclick: move |_| on_read_importers.call(()),
            }
            span { "{READ_IMPORTERS_LABEL}" }
        }
        if let Some(e) = refused {
            crate::cockpit::RuleLibraryRefusalNote {
                id: "rescan-rule-library-refusal",
                message: e.message,
                rule_file: e.rule_file,
            }
        }
        if let Some(rules) = rules {
            RescanRulesNote { id: "rescan-rules-answer", rules }
        }
    }
}

/// A rescan's answer when the code is the same and the rules are not, or could not be compared
/// (#1635), under the button that asked: the server's sentence, the changed rules that have
/// findings and **Run a full inspection**, which opens the Inspection tab and starts nothing.
/// `id` is the element's id, so the Workspace card and a unit's retest keep their own.
#[component]
pub fn RescanRulesNote(id: String, rules: RescanRules) -> Element {
    let nav = try_consume_context::<Signal<CockpitView>>();
    rsx! {
        div { id: "{id}", class: "rescan-rules-answer", role: "status",
            p { class: "preflight-refusal-text", "{rules.message}" }
            if !rules.with_findings.is_empty() {
                p { class: "section-hint", "{CHANGED_RULES_WITH_FINDINGS}" }
                ul { class: "rescan-rules-list",
                    for rule in rules.with_findings.iter() {
                        li { key: "{rule.rule_id}", "{rule.line()}" }
                    }
                }
                if let Some(more) = rules.more_line() {
                    p { class: "section-hint", "{more}" }
                }
            }
            button {
                class: "btn-secondary",
                "data-control": CTRL_RUN_FULL_INSPECTION,
                onclick: move |_| go_to(nav, CockpitView::Onboard),
                "Run a full inspection"
            }
        }
    }
}

/// "Full re-inspection": the existing scan, on the Onboard tab.
#[component]
pub fn FullReinspectionButton(primary: bool) -> Element {
    let nav = try_consume_context::<Signal<CockpitView>>();
    rsx! {
        button {
            class: if primary { "btn-run" } else { "btn-edit-sm" },
            onclick: move |_| go_to(nav, CockpitView::Onboard),
            "Full re-inspection"
        }
    }
}

// ── What a deleted source disables ────────────────────────────────────────────

/// The scan block the cockpit shares with every surface, `None` while no repo's source is
/// deleted (or outside the cockpit).
pub fn use_scan_block() -> Option<ScanBlock> {
    try_consume_context::<Memo<Option<ScanBlock>>>().and_then(|block| block())
}

/// The explanation beside every control a deleted source disables, with the way back.
#[component]
pub fn ScanBlockNotice(block: ScanBlock) -> Element {
    let nav = try_consume_context::<Signal<CockpitView>>();
    let text = scan_block_text(&block);
    rsx! {
        p { class: "scan-block-hint",
            span { "{text}" }
            button {
                class: "btn-edit-sm scan-block-link",
                onclick: move |_| go_to(nav, CockpitView::Workspace),
                "Re-fetch source"
            }
        }
    }
}

/// The id prefix of each not-read row's toggle in [`OverLimitNotice`] (`not-read-row-0`, ...), so a
/// test drives the real control.
pub const NOT_READ_ROW_ID_PREFIX: &str = "not-read-row-";

/// One not-read row of the pre-start check (#855): its line as a toggle that expands to the
/// files. Information only: it never holds Start.
#[component]
fn NotReadRowView(index: usize, row: camerata_ui_core::readiness::NotReadRow) -> Element {
    let mut open = use_signal(|| false);
    let paths = camerata_ui_core::readiness::not_read_row_paths(&row);
    let expanded = open();
    rsx! {
        div { class: "not-read-row",
            button {
                id: "{NOT_READ_ROW_ID_PREFIX}{index}",
                class: "btn-edit-sm not-read-row-toggle",
                r#type: "button",
                title: "{row.line}",
                "aria-expanded": "{expanded}",
                onclick: move |_| open.toggle(),
                if expanded {
                    "\u{25BE} {row.line}"
                } else {
                    "\u{25B8} {row.line}"
                }
            }
            if expanded {
                ul { class: "over-limit-list not-read-paths",
                    for path in paths.iter() {
                        li { key: "{path}", class: "over-limit-row not-read-path", "{path}" }
                    }
                }
            }
        }
    }
}

/// The id prefix of each "Remove pattern" button in [`OverLimitNotice`] (`unmatched-remove-0`, ...).
pub const UNMATCHED_REMOVE_ID_PREFIX: &str = "unmatched-remove-";

/// The id prefix of each "Remove pattern" button of a warned pattern (`warned-remove-0`, ...).
pub const WARNED_REMOVE_ID_PREFIX: &str = "warned-remove-";

/// The id prefix of each "Exclude by agreement" button in [`OverLimitNotice`] (one per listed
/// file: `over-limit-exclude-0`, `over-limit-exclude-1`, and so on), so a test drives the real
/// button.
pub const OVER_LIMIT_EXCLUDE_ID_PREFIX: &str = "over-limit-exclude-";

/// The pre-start check of files over the read limit: what happens to them, every file with its
/// size, and "Exclude by agreement" for each. A file over the limit is a warning and never holds
/// Start; a pattern that matches nothing or cannot be checked does. A second block source beside
/// [`ScanBlockNotice`], for the same Start button.
#[component]
pub fn OverLimitNotice(
    block: camerata_ui_core::readiness::OverLimitBlock,
    #[props(default)] on_exclude: Option<EventHandler<(String, String)>>,
    /// Told the pattern when a listed pattern's "Remove pattern" is clicked.
    #[props(default)]
    on_remove: Option<EventHandler<String>>,
    /// Whether this run's security floor is on; off (AI only), the warning says the files are not
    /// searched for secrets.
    #[props(default = true)]
    floor_on: bool,
) -> Element {
    let text = camerata_ui_core::readiness::over_limit_text(&block, floor_on);
    let unmatched_text = camerata_ui_core::readiness::unmatched_text(&block);
    let generated_text = camerata_ui_core::readiness::generated_text(&block, floor_on);
    let generated_paths = camerata_ui_core::readiness::generated_paths_text(&block);
    let not_inspected_text =
        camerata_ui_core::readiness::not_inspected_note(block.not_inspected_paths.len());
    let not_inspected_paths =
        camerata_ui_core::readiness::not_inspected_paths_line(&block.not_inspected_paths);
    let versions_text = camerata_ui_core::readiness::not_inspected_versions_note(
        block.not_inspected_versions_only_paths.len(),
    );
    let versions_paths = camerata_ui_core::readiness::not_inspected_paths_line(
        &block.not_inspected_versions_only_paths,
    );
    rsx! {
        div { class: "scan-block-hint over-limit-notice", role: "alert",
            if !generated_text.is_empty() {
                p { class: "generated-files-note", "{generated_text}" }
            }
            if !generated_paths.is_empty() {
                p { class: "generated-files-paths", "{generated_paths}" }
            }
            if !not_inspected_text.is_empty() {
                p { class: "not-inspected-files-note", "{not_inspected_text}" }
            }
            if !not_inspected_paths.is_empty() {
                p { class: "not-inspected-files-paths", "{not_inspected_paths}" }
            }
            if !versions_text.is_empty() {
                p { class: "not-inspected-versions-note", "{versions_text}" }
            }
            if !versions_paths.is_empty() {
                p { class: "not-inspected-versions-paths", "{versions_paths}" }
            }
            if !block.not_read_rows.is_empty() {
                // Dozens of rows on a many-repo scan: collapsed by default, the open body scrolls.
                details { class: "not-read-groups",
                    summary { class: "not-read-summary",
                        span { class: "not-read-title", "Files not read" }
                        span { class: "not-read-count",
                            "{camerata_ui_core::readiness::not_read_file_count(&block.not_read_rows)}"
                        }
                    }
                    p { class: "not-read-note", "{camerata_ui_core::readiness::NOT_READ_ROWS_NOTE}" }
                    div { class: "not-read-rows-body",
                        for (i , row) in block.not_read_rows.iter().enumerate() {
                            NotReadRowView { key: "{row.line}", index: i, row: row.clone() }
                        }
                    }
                }
            }
            if !block.general_rules_only.is_empty() {
                div { class: "general-rules-only",
                    p { class: "general-rules-only-heading",
                        "{camerata_ui_core::readiness::GENERAL_RULES_ONLY_HEADING}"
                    }
                    ul { class: "over-limit-list",
                        for line in block.general_rules_only.iter() {
                            li { key: "{line}", class: "over-limit-row general-rules-only-row",
                                "{line}"
                            }
                        }
                    }
                }
            }
            if !text.is_empty() {
                p { "{text}" }
            }
            ul { class: "over-limit-list",
                for (i , file) in block.files.iter().enumerate() {
                    li { key: "{file.repo}/{file.path}", class: "over-limit-row",
                        span { "{camerata_ui_core::readiness::over_limit_file_line(file)}" }
                        button {
                            id: "{OVER_LIMIT_EXCLUDE_ID_PREFIX}{i}",
                            class: "btn-edit-sm scan-block-link",
                            r#type: "button",
                            onclick: {
                                let (repo, path) = (file.repo.clone(), file.path.clone());
                                move |_| {
                                    if let Some(on_exclude) = on_exclude {
                                        on_exclude.call((repo.clone(), path.clone()));
                                    }
                                }
                            },
                            "Exclude by agreement"
                        }
                    }
                }
            }
            if !block.warned.is_empty() {
                p { "{camerata_ui_core::readiness::warned_text(&block)}" }
                ul { class: "over-limit-list",
                    for (i , (pattern , note)) in block.warned.iter().enumerate() {
                        li { key: "{pattern}", class: "over-limit-row",
                            span {
                                "{pattern}"
                                if !note.is_empty() {
                                    " (matches no file: {note})"
                                }
                            }
                            button {
                                id: "{WARNED_REMOVE_ID_PREFIX}{i}",
                                class: "btn-edit-sm scan-block-link",
                                r#type: "button",
                                onclick: {
                                    let pattern = pattern.clone();
                                    move |_| {
                                        if let Some(on_remove) = on_remove {
                                            on_remove.call(pattern.clone());
                                        }
                                    }
                                },
                                "Remove pattern"
                            }
                        }
                    }
                }
            }
            if !block.unchecked.is_empty() {
                p { "{camerata_ui_core::readiness::unchecked_text(&block)}" }
                ul { class: "over-limit-list",
                    for pattern in block.unchecked.iter() {
                        li { key: "{pattern}", class: "over-limit-row", span { "{pattern}" } }
                    }
                }
            }
            if !block.unmatched.is_empty() {
                p { "{unmatched_text}" }
                ul { class: "over-limit-list",
                    for (i , pattern) in block.unmatched.iter().enumerate() {
                        li { key: "{pattern}", class: "over-limit-row",
                            span {
                                "{pattern}"
                                if let Some(note) = block.unmatched_notes.get(i).filter(|n| !n.is_empty()) {
                                    " (matches no file: {note})"
                                }
                            }
                            button {
                                id: "{UNMATCHED_REMOVE_ID_PREFIX}{i}",
                                class: "btn-edit-sm scan-block-link",
                                r#type: "button",
                                onclick: {
                                    let pattern = pattern.clone();
                                    move |_| {
                                        if let Some(on_remove) = on_remove {
                                            on_remove.call(pattern.clone());
                                        }
                                    }
                                },
                                "Remove pattern"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_script_embeds_the_text_as_one_escaped_literal() {
        let script = copy_script("line1\n\"quoted\" </script>").expect("encodes");
        assert!(
            script.contains(r#"var t = "line1\n\"quoted\" </script>";"#),
            "{script}"
        );
        assert!(script.ends_with("return ok;"));
    }

    #[test]
    fn a_refusal_reads_code_and_message_off_the_body() {
        let body = serde_json::json!({
            "ok": false,
            "code": "dirty_tree",
            "message": "Commit or push first.",
        });
        let e = ApiError::from_body(&body, "fallback");
        assert_eq!(e.code, "dirty_tree");
        assert_eq!(e.message, "Commit or push first.");
        let bare = ApiError::from_body(&serde_json::json!({}), "fallback");
        assert_eq!(bare.message, "fallback");
    }

    #[test]
    fn the_plan_deserializes_from_the_preview_body() {
        let plan: DeletePlanView = serde_json::from_value(serde_json::json!({
            "repo": "acme/app",
            "item_view": [{ "label": "checkout", "path": "/w/acme/app", "counts": "12 files, 3.4 KB" }],
            "total_summary": "12 files, 3.4 KB",
            "warnings": ["This checkout has uncommitted changes (2 items)"],
            "method": "Removed with remove_dir_all.",
            "items": [],
        }))
        .unwrap();
        assert_eq!(plan.item_view[0].label, "checkout");
        assert_eq!(plan.warnings.len(), 1);
    }

    // ── SSR render tests (props-only views) ───────────────────────────────────────

    fn plan(warnings: &[&str]) -> DeletePlanView {
        DeletePlanView {
            item_view: vec![
                PlanLine {
                    label: "checkout".to_string(),
                    path: "/w/acme/app".to_string(),
                    counts: "2,729 files, 182.9 MB".to_string(),
                },
                PlanLine {
                    label: "model session file".to_string(),
                    path: "/h/.claude/projects/x/abc.jsonl".to_string(),
                    counts: "12.0 KB".to_string(),
                },
            ],
            total_summary: "2,730 files, 182.9 MB".to_string(),
            warnings: warnings.iter().map(|w| (*w).to_string()).collect(),
            method: "Removed with remove_dir_all.".to_string(),
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct ModalCase {
        typed: String,
        warnings: Vec<String>,
        ticked: bool,
        refusal: Option<String>,
        loaded: bool,
    }

    fn render_modal(case: ModalCase) -> String {
        // A Dioxus root component: the runtime calls it as `fn(Props) -> Element`.
        #[allow(clippy::needless_pass_by_value)]
        fn harness(case: ModalCase) -> Element {
            let warnings: Vec<&str> = case.warnings.iter().map(String::as_str).collect();
            rsx! {
                DeleteSourceModalView {
                    repo: "acme/app".to_string(),
                    plan: case.loaded.then(|| plan(&warnings)),
                    typed: case.typed.clone(),
                    ticked: case.ticked,
                    busy: false,
                    refusal: case.refusal.clone(),
                    result: None,
                    result_note: None,
                    on_typed: move |_| {},
                    on_tick: move |_| {},
                    on_confirm: move |_| {},
                    on_cancel: move |_| {},
                    on_done: move |_| {},
                    on_copy: move |_| {},
                    on_save: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new_with_props(harness, case);
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    /// The opening tag of the destructive button, where `disabled` shows up when it is set.
    fn delete_button_tag(html: &str) -> String {
        let at = html
            .find("btn-solid-danger")
            .expect("the delete button renders");
        let start = html[..at].rfind("<button").expect("inside a button");
        let end = html[at..].find('>').expect("tag closes") + at;
        html[start..=end].to_string()
    }

    fn case(typed: &str, warnings: &[&str], ticked: bool) -> ModalCase {
        ModalCase {
            typed: typed.to_string(),
            warnings: warnings.iter().map(|w| (*w).to_string()).collect(),
            ticked,
            refusal: None,
            loaded: true,
        }
    }

    #[test]
    fn danger_modal_confirm_disabled_until_exact_name() {
        let wrong = [
            "",
            "acme/ap",
            "acme/app ",
            " acme/app",
            "ACME/APP",
            "acme/app2",
        ];
        for typed in wrong {
            let html = render_modal(case(typed, &[], false));
            let tag = delete_button_tag(&html);
            assert!(
                tag.contains("disabled"),
                "typed {typed:?} must not enable: {tag}"
            );
        }
        let html = render_modal(case("acme/app", &[], false));
        let tag = delete_button_tag(&html);
        assert!(
            !tag.contains("disabled"),
            "the exact name enables it: {tag}"
        );
        assert!(html.contains("Delete acme/app from this machine"));
        // The plan lists each location with its counts, and the totals.
        assert!(html.contains("2,729 files, 182.9 MB"));
        assert!(html.contains("model session file"));
        assert!(html.contains("Total: 2,730 files, 182.9 MB"));
        assert!(html.contains("Removed with remove_dir_all."));
    }

    #[test]
    fn danger_modal_shows_tick_only_when_warnings_present() {
        let clean = render_modal(case("acme/app", &[], false));
        assert!(!clean.contains("Delete uncommitted work too"), "{clean}");

        let warned = ["This checkout has uncommitted changes (3 items)"];
        let unticked = render_modal(case("acme/app", &warned, false));
        assert!(unticked.contains("Delete uncommitted work too"));
        assert!(unticked.contains("uncommitted changes (3 items)"));
        // The right name is not enough while the warning stands.
        assert!(delete_button_tag(&unticked).contains("disabled"));

        let ticked = render_modal(case("acme/app", &warned, true));
        assert!(!delete_button_tag(&ticked).contains("disabled"));
        // And the tick alone does not enable it either.
        let tick_only = render_modal(case("", &warned, true));
        assert!(delete_button_tag(&tick_only).contains("disabled"));
    }

    #[test]
    fn danger_modal_renders_refusal_message() {
        let mut refused = case("acme/app", &[], false);
        refused.loaded = false;
        refused.refusal = Some(
            "acme/app has no remote called origin, so Camerata cannot prove it is on GitHub."
                .to_string(),
        );
        let html = render_modal(refused);
        assert!(html.contains("src-refusal"), "{html}");
        assert!(html.contains("cannot prove it is on GitHub"));
        // No plan loaded means nothing can be confirmed.
        assert!(delete_button_tag(&html).contains("disabled"));
        assert!(!html.contains("Checking what will be removed"));
    }

    #[test]
    fn danger_modal_shows_the_record_after_deletion() {
        fn harness() -> Element {
            rsx! {
                DeleteSourceModalView {
                    repo: "acme/app".to_string(),
                    plan: None,
                    typed: String::new(),
                    ticked: false,
                    busy: false,
                    refusal: None,
                    result: Some("Camerata source deletion record\nRepository  acme/app".to_string()),
                    result_note: None,
                    on_typed: move |_| {},
                    on_tick: move |_| {},
                    on_confirm: move |_| {},
                    on_cancel: move |_| {},
                    on_done: move |_| {},
                    on_copy: move |_| {},
                    on_save: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("Camerata source deletion record"));
        assert!(html.contains("Copy record"));
        assert!(html.contains("Save record as .txt"));
        assert!(html.contains(">Done<"));
        assert!(
            !html.contains("btn-solid-danger"),
            "the form is gone once it ran"
        );
    }

    fn render_refetch(probe: ProbeState, inspected: Option<&str>) -> String {
        #[derive(Clone, PartialEq, Props)]
        struct Case {
            probe: ProbeState,
            inspected: Option<String>,
        }
        // A Dioxus root component: the runtime calls it as `fn(Props) -> Element`.
        #[allow(clippy::needless_pass_by_value)]
        fn harness(case: Case) -> Element {
            rsx! {
                RefetchDialogView {
                    repo: "acme/app".to_string(),
                    destination: "/w/acme/app".to_string(),
                    probe: case.probe.clone(),
                    inspected_sha: case.inspected,
                    inspected_at: Some("2026-10-24T10:05:00Z".to_string()),
                    choice: RefetchChoice::Latest,
                    busy: false,
                    error: None,
                    on_choice: move |_| {},
                    on_retry: move |_| {},
                    on_add_token: move |_| {},
                    on_confirm: move |_| {},
                    on_cancel: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new_with_props(
            harness,
            Case {
                probe,
                inspected: inspected.map(str::to_string),
            },
        );
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    #[test]
    fn refetch_dialog_offers_latest_and_the_inspected_commit() {
        let head = "9b7e21c0000bbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let inspected = "3f2a9c14e0b7aaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let html = render_refetch(
            ProbeState::Ready(RemoteProbe {
                default_branch: Some("main".to_string()),
                head_sha: head.to_string(),
            }),
            Some(inspected),
        );
        assert!(html.contains("Latest from main (9b7e21c)"), "{html}");
        assert!(html.contains("The inspected commit 3f2a9c1, 24 Oct 2026"));
        assert!(html.contains("The clone still has full history."));
        assert!(html.contains("Into /w/acme/app"));
        assert!(html.contains(">Re-fetch<"));
    }

    #[test]
    fn refetch_dialog_waits_for_github_and_reports_its_errors() {
        let loading = render_refetch(ProbeState::Loading, None);
        assert!(loading.contains("Checking GitHub"));
        assert!(
            !loading.contains("type=\"radio\""),
            "no radios until GitHub answers"
        );

        let failed = render_refetch(
            ProbeState::Failed(ApiError {
                code: "no_token".to_string(),
                message: "No GitHub token is set. Add one under Credentials.".to_string(),
                rule_file: None,
                running_job: None,
            }),
            None,
        );
        assert!(failed.contains("No GitHub token is set."));
        assert!(failed.contains("Add a token"));
        assert!(failed.contains("Retry"));

        let other = render_refetch(
            ProbeState::Failed(ApiError {
                code: "network".to_string(),
                message: "could not resolve host".to_string(),
                rule_file: None,
                running_job: None,
            }),
            None,
        );
        assert!(
            !other.contains("Add a token"),
            "only a missing token links to Credentials"
        );
        assert!(other.contains("Retry"));
    }

    // ── wiremock: the BFF calls read the server's contracts ──────────────────────

    async fn mounted(
        http_method: &str,
        route: &str,
        status: u16,
        body: serde_json::Value,
    ) -> (wiremock::MockServer, camerata_test_env::EnvGuard) {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method(http_method))
            .and(path(route))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(&server)
            .await;
        let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        (server, env)
    }

    async fn posts(server: &wiremock::MockServer) -> Vec<wiremock::Request> {
        let mut requests = server.received_requests().await.unwrap();
        requests.retain(|r| r.method.as_str() == "POST");
        requests
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn preview_delete_returns_the_plan_or_the_servers_refusal() {
        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/delete-preview",
            200,
            serde_json::json!({ "ok": true, "plan": {
                "item_view": [{ "label": "checkout", "path": "/w", "counts": "1 files, 1 B" }],
                "total_summary": "1 files, 1 B", "warnings": [], "method": "m",
            }}),
        )
        .await;
        let plan = preview_delete(&AppFolder::default(), "p1", "acme/app")
            .await
            .expect("plan");
        assert_eq!(plan.item_view.len(), 1);

        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/delete-preview",
            409,
            serde_json::json!({ "ok": false, "code": "scan_in_progress",
                "message": "A scan of acme/app is running. Wait for it to finish." }),
        )
        .await;
        let err = preview_delete(&AppFolder::default(), "p1", "acme/app")
            .await
            .expect_err("refused");
        assert_eq!(err.code, "scan_in_progress");
        assert!(err.message.contains("Wait for it to finish"));
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn delete_source_sends_the_typed_text_and_reads_the_record_id() {
        let (server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/delete",
            200,
            serde_json::json!({ "ok": true, "record": { "id": "del-1" }, "status": {} }),
        )
        .await;
        let done = delete_source(&AppFolder::default(), "p1", "acme/app", "acme/app", true)
            .await
            .expect("deleted");
        assert_eq!(done.record_id, "del-1");
        assert_eq!(done.partial_message, None);
        let sent: serde_json::Value =
            serde_json::from_slice(&posts(&server).await[0].body).unwrap();
        assert_eq!(sent["confirm"], "acme/app");
        assert_eq!(sent["include_uncommitted"], true);

        // A partial deletion still wrote its record: the modal shows it, with the warning.
        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/delete",
            200,
            serde_json::json!({ "ok": false, "code": "partial", "record": { "id": "del-2" },
                "message": "1 location could not be removed; see the record." }),
        )
        .await;
        let partial = delete_source(&AppFolder::default(), "p1", "acme/app", "acme/app", false)
            .await
            .expect("record");
        assert_eq!(partial.record_id, "del-2");
        assert!(partial
            .partial_message
            .unwrap()
            .contains("could not be removed"));

        // A refusal has no record and surfaces the sentence.
        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/delete",
            409,
            serde_json::json!({ "ok": false, "code": "confirmation_mismatch",
                "message": "The typed name does not match." }),
        )
        .await;
        let err = delete_source(&AppFolder::default(), "p1", "acme/app", "nope", false)
            .await
            .expect_err("refused");
        assert_eq!(err.message, "The typed name does not match.");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn refetch_maps_latest_commit_and_the_unreachable_commit_notice() {
        let (server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/refetch",
            200,
            serde_json::json!({ "ok": true, "status": {}, "renamed_to": "acme/app2" }),
        )
        .await;
        let sha = "3f2a9c14e0b7aaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let done = refetch_source(
            &AppFolder::default(),
            "p1",
            "acme/app",
            RefetchChoice::Inspected,
            Some(sha),
        )
        .await
        .expect("fetched");
        assert_eq!(done.renamed_to.as_deref(), Some("acme/app2"));
        let sent: serde_json::Value =
            serde_json::from_slice(&posts(&server).await[0].body).unwrap();
        assert_eq!(
            sent["target"],
            serde_json::json!({ "kind": "commit", "sha": sha })
        );

        // Latest never sends a sha, even when one is known.
        let _ = refetch_source(
            &AppFolder::default(),
            "p1",
            "acme/app",
            RefetchChoice::Latest,
            Some(sha),
        )
        .await;
        let sent: serde_json::Value =
            serde_json::from_slice(&posts(&server).await[1].body).unwrap();
        assert_eq!(sent["target"], serde_json::json!({ "kind": "latest" }));

        // The latest clone is in place; only the requested commit was unavailable.
        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/refetch",
            200,
            serde_json::json!({ "ok": false, "code": "commit_not_on_remote",
                "message": "The inspected commit is not reachable.", "status": {} }),
        )
        .await;
        let notice = refetch_source(
            &AppFolder::default(),
            "p1",
            "acme/app",
            RefetchChoice::Inspected,
            Some(sha),
        )
        .await
        .expect("latest was fetched");
        assert!(notice.notice.unwrap().contains("not reachable"));

        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/refetch",
            409,
            serde_json::json!({ "ok": false, "code": "auth_failed", "message": "GitHub refused the token." }),
        )
        .await;
        let err = refetch_source(
            &AppFolder::default(),
            "p1",
            "acme/app",
            RefetchChoice::Latest,
            None,
        )
        .await
        .expect_err("refused");
        assert_eq!(err.code, "auth_failed");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn rescan_changes_starts_a_job_with_the_delta_header_or_reports_nothing_changed() {
        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/rescan-changes",
            200,
            serde_json::json!({ "ok": true, "job_id": "job-9", "notes": [],
                "changed_files": 6, "from_sha": "3f2a9c14e0b7aaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "to_sha": "9b7e21c0000bbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "commits_newer": 14 }),
        )
        .await;
        assert_eq!(
            rescan_changes(&AppFolder::default(), "p1", "acme/app")
                .await
                .expect("started"),
            RescanStarted::Job {
                job_id: "job-9".to_string(),
                header: "Delta retest of changes since 3f2a9c1 (14 commits, 6 files changed)"
                    .to_string(),
                rules: None,
            }
        );

        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/rescan-changes",
            200,
            serde_json::json!({ "ok": true, "nothing_changed": true }),
        )
        .await;
        assert_eq!(
            rescan_changes(&AppFolder::default(), "p1", "acme/app")
                .await
                .expect("ok"),
            RescanStarted::NothingChanged
        );
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn probe_remote_reads_branch_and_head_and_the_error_code() {
        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/remote",
            200,
            serde_json::json!({ "ok": true, "default_branch": "main", "head_sha": "9b7e21c0000", "head_date": null }),
        )
        .await;
        let found = probe_remote("p1", "acme/app").await.expect("probe");
        assert_eq!(found.default_branch.as_deref(), Some("main"));
        assert_eq!(found.head_sha, "9b7e21c0000");

        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/remote",
            409,
            serde_json::json!({ "ok": false, "code": "no_token", "message": "No GitHub token is set." }),
        )
        .await;
        assert_eq!(
            probe_remote("p1", "acme/app").await.unwrap_err().code,
            "no_token"
        );
    }

    #[test]
    fn scan_block_notice_says_what_was_deleted_and_offers_the_way_back() {
        fn harness() -> Element {
            rsx! {
                ScanBlockNotice {
                    block: ScanBlock {
                        repos: vec![("acme/app".to_string(), "2026-10-24T17:40:19Z".to_string())],
                    },
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains(
            "Source for acme/app was deleted on 24 Oct 2026. Re-fetch source from the Workspace tab to rescan."
        ));
        assert!(html.contains("Re-fetch source"));
    }

    // ── "Finish deleting", the real component against a stub server (#889) ──────────

    #[derive(Default)]
    struct Marked(Vec<(String, dioxus::dioxus_core::ElementId)>);

    impl Marked {
        fn take(&mut self, m: &dioxus::dioxus_core::Mutations) {
            use dioxus::dioxus_core::{AttributeValue, Mutation};
            for e in &m.edits {
                if let Mutation::SetAttribute {
                    name: "data-test",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } = e
                {
                    self.0.push((text.clone(), *id));
                }
            }
        }
        fn get(&self, mark: &str) -> dioxus::dioxus_core::ElementId {
            self.0
                .iter()
                .rev()
                .find(|(t, _)| t == mark)
                .map(|(_, id)| *id)
                .unwrap_or_else(|| panic!("no element marked {mark}: {:?}", self.0))
        }
    }

    async fn pump_marks(vdom: &mut VirtualDom, marks: &mut Marked, ms: u64) {
        let mut turns = crate::click_harness::PageTurns::over(std::time::Duration::from_millis(ms));
        while turns.next(vdom).await {
            marks.take(&vdom.render_immediate_to_vec());
        }
    }

    fn click_on(vdom: &VirtualDom, id: dioxus::dioxus_core::ElementId) {
        use std::any::Any;
        use std::rc::Rc;
        let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
        let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        vdom.runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
    }

    fn type_into(vdom: &VirtualDom, id: dioxus::dioxus_core::ElementId, value: &str) {
        use std::any::Any;
        use std::rc::Rc;
        let data: Box<dyn Any> = Box::new(dioxus::html::SerializedFormData::new(
            value.to_string(),
            Default::default(),
        ));
        let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        vdom.runtime()
            .handle_event("input", dioxus::dioxus_core::Event::new(platform, true), id);
    }

    thread_local! {
        static FINISHED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn finish_deleting_card() -> Element {
        rsx! {
            FinishDeleting {
                project_id: "p1".to_string(),
                repo: "acme/app".to_string(),
                on_done: move |line: String| {
                    FINISHED.with(|f| f.borrow_mut().push(line));
                },
            }
        }
    }

    /// Asking sends nothing; the confirm waits for the exact repository name; then one delete is
    /// sent with that name and the result line says the rest was removed.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn finish_deleting_asks_for_the_name_then_sends_the_delete_and_shows_the_result() {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let (server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/delete",
            200,
            serde_json::json!({ "ok": true, "record": { "id": "del-3" }, "status": {} }),
        )
        .await;
        let mut vdom = VirtualDom::new(finish_deleting_card);
        let mut marks = Marked::default();
        marks.take(&vdom.rebuild_to_vec());
        click_on(&vdom, marks.get("fd-open"));
        pump_marks(&mut vdom, &mut marks, 100).await;
        assert!(server.received_requests().await.unwrap().is_empty());

        // A wrong name leaves the confirm disabled and a click sends nothing.
        type_into(&vdom, marks.get("fd-name"), "acme/other");
        pump_marks(&mut vdom, &mut marks, 100).await;
        click_on(&vdom, marks.get("fd-confirm"));
        pump_marks(&mut vdom, &mut marks, 100).await;
        assert!(
            server.received_requests().await.unwrap().is_empty(),
            "a click with the wrong name sends nothing"
        );

        type_into(&vdom, marks.get("fd-name"), "acme/app");
        pump_marks(&mut vdom, &mut marks, 100).await;
        click_on(&vdom, marks.get("fd-confirm"));
        pump_marks(&mut vdom, &mut marks, 500).await;

        let sent = posts(&server).await;
        assert_eq!(sent.len(), 1, "one delete is sent");
        let body: serde_json::Value = serde_json::from_slice(&sent[0].body).unwrap();
        assert_eq!(body["confirm"], "acme/app");
        assert_eq!(body["include_uncommitted"], false);
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("What the first delete left was removed from this machine."),
            "{html}"
        );
        assert!(
            !html.contains("Finish deleting"),
            "the action is gone: {html}"
        );
    }

    /// A refusal or a partial result is shown in plain words and the action stays.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn finish_deleting_shows_why_it_could_not_finish_and_keeps_the_action() {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let (_server, _env) = mounted(
            "POST",
            "/api/projects/p1/repos/acme%2Fapp/source/delete",
            200,
            serde_json::json!({ "ok": false, "code": "partial", "record": { "id": "del-4" },
                "message": "1 location could not be removed; see the record." }),
        )
        .await;
        let mut vdom = VirtualDom::new(finish_deleting_card);
        let mut marks = Marked::default();
        marks.take(&vdom.rebuild_to_vec());
        click_on(&vdom, marks.get("fd-open"));
        pump_marks(&mut vdom, &mut marks, 100).await;
        type_into(&vdom, marks.get("fd-name"), "acme/app");
        pump_marks(&mut vdom, &mut marks, 100).await;
        click_on(&vdom, marks.get("fd-confirm"));
        pump_marks(&mut vdom, &mut marks, 500).await;
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("1 location could not be removed; see the record."),
            "{html}"
        );
        assert!(html.contains("finish-deleting-confirm-button"), "{html}");
    }

    /// The card under the app's marks, with what the chat is told was deleted.
    fn card_beside_the_chat() -> Element {
        crate::chat::provide_row_chats();
        let told = crate::chat::use_row_chat_marks().deleted_source();
        rsx! {
            p { "chat was told: {told.read().is_some()}" }
            {finish_deleting_card()}
        }
    }

    /// The chat drops what is only there when something was deleted, and not after a refusal.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn finish_deleting_tells_the_chat_only_when_something_was_deleted() {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let refused = serde_json::json!({ "ok": false, "code": "scan_in_progress",
            "message": "An inspection is running, so nothing was deleted." });
        let partial = serde_json::json!({ "ok": false, "code": "partial",
            "record": { "id": "del-4" }, "message": "1 location could not be removed." });
        for (status, answer, told) in [(409, refused, false), (200, partial, true)] {
            let words = answer["message"].as_str().unwrap().to_string();
            let route = "/api/projects/p1/repos/acme%2Fapp/source/delete";
            let (_server, _env) = mounted("POST", route, status, answer).await;
            let mut vdom = VirtualDom::new(card_beside_the_chat);
            let mut marks = Marked::default();
            marks.take(&vdom.rebuild_to_vec());
            click_on(&vdom, marks.get("fd-open"));
            pump_marks(&mut vdom, &mut marks, 100).await;
            type_into(&vdom, marks.get("fd-name"), "acme/app");
            pump_marks(&mut vdom, &mut marks, 100).await;
            click_on(&vdom, marks.get("fd-confirm"));
            pump_marks(&mut vdom, &mut marks, 500).await;
            let html = dioxus_ssr::render(&vdom);
            assert!(html.contains(&words), "{html}");
            assert!(html.contains(&format!("chat was told: {told}")), "{html}");
        }
    }
}
