//! The deep report and audit report export panels and the client name setup.

use super::package_place::PackageSave;
use super::running_export::{use_reread_after_a_refusal, use_saved_id};
use super::*;
use crate::cockpit::kept_forms::{use_field, NotSavedLine};
use crate::cockpit::settings_overlay::{OpenTheSetting, CLIENT_NAME, CLIENT_NAME_FORM};
use camerata_ui_core::export_progress::Running;

/// The `inspection` query of an export request: the opened inspection's id (#790), or nothing
/// for the latest.
pub(super) fn inspection_query(inspection: Option<&str>) -> Vec<(&'static str, String)> {
    inspection
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| vec![("inspection", id.to_string())])
        .unwrap_or_default()
}

/// The inspection the page has open (#790): `None` is the latest, and so is a page with no
/// [`OpenInspection`](crate::cockpit::review_shell::OpenInspection) (the desktop app's own).
pub(in crate::cockpit) fn opened_inspection() -> Option<String> {
    try_use_context::<crate::cockpit::review_shell::OpenInspection>()
        .and_then(|opened| opened.0.read().clone())
}

/// An export the server refused: its own sentence, and whether the refusal offers the key-value
/// check of the saved inspection (#1005: the inspection has no readable record of the key values
/// its secret search found, so the server answers `key_value_check` beside the message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::cockpit) struct ExportRefusal {
    pub message: String,
    pub key_value_check: bool,
}

impl ExportRefusal {
    /// A failure with no server answer (the request did not go out, the body did not read).
    pub(in crate::cockpit) fn plain(e: impl std::fmt::Display) -> Self {
        Self {
            message: e.to_string(),
            key_value_check: false,
        }
    }

    /// The refusal a non-2xx answer carries: its `message` (else `fallback`) and its offer.
    pub(in crate::cockpit) async fn of(resp: reqwest::Response, fallback: &str) -> Self {
        let body = resp.json::<serde_json::Value>().await.ok();
        let message = body
            .as_ref()
            .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(String::from))
            .unwrap_or_else(|| fallback.to_string());
        let key_value_check = body
            .as_ref()
            .is_some_and(|v| v.get("key_value_check").is_some_and(|o| o.is_object()));
        Self {
            message,
            key_value_check,
        }
    }
}

/// Fetch and return the Markdown deep report for the active project from
/// `GET /api/projects/:id/deep-report`: the Markdown on success, else the server's own sentence
/// (`message`), so a refusal reaches the operator. #924: the route refuses with 422
/// `{ok:false, gate:"key_values", message, problems}` when the report holds a key value the run's
/// secret search found, and the message names the file and the line, never the value.
///
/// BUG 3 fix: SOC-2 inclusion is decided SERVER-SIDE via the `soc2` feature flag
/// (`export_deep_report` drives it off `state.feature_flags.soc2`). The client used
/// to send `?include_soc2=<bool>`, but the server ignored it — the query param was a
/// dead lever giving false control. It is dropped; the server owns the decision.
pub(in crate::cockpit) async fn fetch_deep_report(
    project_id: &str,
    inspection: Option<&str>,
) -> Result<String, ExportRefusal> {
    let url = format!(
        "{}/api/projects/{}/deep-report",
        crate::bff_base(),
        project_id,
    );
    let resp = reqwest::Client::new()
        .get(url)
        .query(&inspection_query(inspection))
        .send()
        .await
        .map_err(ExportRefusal::plain)?;
    if resp.status().is_success() {
        return resp.text().await.map_err(ExportRefusal::plain);
    }
    Err(ExportRefusal::of(
        resp,
        "The deep report could not be exported. Run an audit with the deep tier first.",
    )
    .await)
}

/// The `data-control` mark of the deep report export button (the click tests find it by it).
pub(in crate::cockpit) const EXPORT_DEEP_REPORT_MARK: &str = "export-deep-report";

/// The deep-report export panel: a single button that calls the export endpoint and
/// shows the resulting Markdown in a scrollable modal. The SOC-2 section is only
/// included when the `soc2` feature flag is on (Feature 5 gate).
///
/// Placed in the Onboard view after the audit findings, below the deep-tier results.
#[component]
pub(in crate::cockpit) fn DeepReportExportPanel(project_id: String, soc2_enabled: bool) -> Element {
    if !crate::features::on(crate::features::Feature::DeepSecurityReview) {
        return rsx! {};
    }
    rsx! { DeepReportExportPanelBody { project_id, soc2_enabled } }
}

#[component]
fn DeepReportExportPanelBody(project_id: String, soc2_enabled: bool) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut loading = use_signal(|| false);
    let mut report_md: Signal<Option<String>> = use_signal(|| None);
    // An earlier inspection's deep report is refused by the server: only the latest one is kept.
    let opened = opened_inspection();
    // #1005: the refusal of an inspection with no key-value record, shown with its action.
    let mut needs_check: Signal<Option<String>> = use_signal(|| None);
    let check_project = project_id.clone();

    rsx! {
        div { class: "deep-export-panel",
            p { class: "section-label", "Export deep security review report (internal)" }
            p { class: "section-hint",
                "Internal working notes, not reviewed, not for the client. \
                 Downloads the full deep-tier analysis as a Markdown document. \
                 Includes deep security findings and threat model."
                if soc2_enabled {
                    " SOC-2 gap analysis is also included."
                }
                if !soc2_enabled {
                    " SOC-2 gap analysis is disabled for this workspace (feature flag off)."
                }
            }
            button {
                class: "btn-run",
                "data-control": EXPORT_DEEP_REPORT_MARK,
                disabled: loading(),
                onclick: move |_| {
                    let pid = project_id.clone();
                    let inspection = opened.clone();
                    loading.set(true);
                    spawn(async move {
                        let _guard = crate::loading::LoadingGuard::new();
                        // SOC-2 inclusion is feature-flag-driven server-side; no client param.
                        match fetch_deep_report(&pid, inspection.as_deref()).await {
                            Ok(md) => {
                                needs_check.set(None);
                                report_md.set(Some(md));
                            }
                            Err(r) if r.key_value_check => needs_check.set(Some(r.message)),
                            Err(r) => crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Error,
                                r.message,
                            ),
                        }
                        loading.set(false);
                    });
                },
                if loading() { "Exporting\u{2026}" } else { "Export deep report (Markdown)" }
            }
            super::key_value_check::KeyValueCheckOffer { project_id: check_project, refusal: needs_check }
            if let Some(md) = report_md.read().clone() {
                div { class: "deep-export-modal-overlay",
                    onclick: move |_| report_md.set(None),
                    div { class: "deep-export-modal",
                        onclick: move |e| e.stop_propagation(),
                        crate::cockpit::esc::EscLayer { on_close: move |()| report_md.set(None) }
                        div { class: "deep-export-modal-head",
                            p { class: "deep-export-modal-title", "Deep security review report (internal working notes)" }
                            button {
                                class: "rule-modal-close",
                                onclick: move |_| report_md.set(None),
                                "\u{00D7}"
                            }
                        }
                        textarea {
                            class: "deep-export-body",
                            readonly: true,
                            value: "{md}",
                        }
                        button {
                            class: "btn-edit-sm",
                            onclick: move |_| {
                                let md_copy = md.clone();
                                spawn(async move {
                                    let _ = save_csv("camerata-deep-report-INTERNAL.md", md_copy).await;
                                });
                            },
                            "Save to file"
                        }
                    }
                }
            }
        }
    }
}

/// A package the server built, with the places that still sound like a certificate, if any.
pub(in crate::cockpit) struct ExportedPackage {
    pub bytes: Vec<u8>,
    pub filename: String,
    pub words_left: Option<camerata_api_types::review_view::WordsLeft>,
}

/// POST the product-export request (dispositions + options) and, on success, return
/// `(zip_bytes, suggested_filename)` — the filename is read off the server's
/// `Content-Disposition` header (`camerata-audit-{repo}-{shortsha}.zip`) so the save dialog
/// defaults to something meaningful; falls back to a generic name if the header is missing
/// or unparsable. On a non-2xx response, returns the server's `{ "message": "…" }` text
/// (or a generic fallback) as `Err` for the caller to toast.
///
/// This is the PRIMARY export ("instead of a PDF export... a product export" — the owner's
/// ruling): the zip contains the same curated PDF the old `/audit-report` route produces,
/// PLUS a fully-formatted Excel workbook (every finding, false positives on their own
/// sheet, a coverage sheet) and a README.txt manifest. `/api/projects/:id/audit-report`
/// itself is left in place for one release (see `docs/design/2026-07-27_product-export.md`)
/// but this panel's button no longer targets it.
pub(in crate::cockpit) async fn export_product_zip(
    project_id: &str,
    inspection: Option<&str>,
    name: &str,
    dispositions: &std::collections::HashMap<String, Disposition>,
    options: &camerata_ui_core::product_export::ProductExportOptions,
) -> Result<ExportedPackage, ExportRefusal> {
    let url = format!(
        "{}/api/projects/{}/product-export",
        crate::bff_base(),
        project_id,
    );
    let resp = reqwest::Client::new()
        .post(url)
        // The inspection the page shows (#790), and the name this export is asked about by (#1715).
        .query(&inspection_query(inspection))
        .query(&[("export", name)])
        // The client name is not sent: the server reads it from the project's inspection setup
        // (`Project::client_name`), so every export names the same client.
        .json(&camerata_ui_core::product_export::request_body(
            dispositions,
            options,
        ))
        .send()
        .await
        .map_err(ExportRefusal::plain)?;

    if !resp.status().is_success() {
        return Err(ExportRefusal::of(resp, "Product export failed.").await);
    }

    let filename = resp
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split("filename=\"").nth(1))
        .map(|s| s.trim_end_matches('"').to_string())
        .unwrap_or_else(|| "camerata-audit-export.zip".to_string());

    let words_left = resp
        .headers()
        .get(camerata_api_types::review_view::WORDS_LEFT_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| serde_json::from_str(s).ok());

    let bytes = resp.bytes().await.map_err(ExportRefusal::plain)?.to_vec();
    Ok(ExportedPackage {
        bytes,
        filename,
        words_left,
    })
}

/// The inspection setup's client-name field: who the inspection is for. Saved to the project
/// when the field loses focus after an edit (`POST /api/projects/:id/client-name`); every export
/// prints it in the confidentiality line, and the export refuses while it is blank, so the
/// field says so until it is filled.
#[component]
pub(in crate::cockpit) fn ClientNameSetup(
    project_id: String,
    initial: String,
    /// Locked while a run is in flight (the field is shown but cannot be edited).
    #[props(default)]
    disabled: bool,
) -> Element {
    // The field keeps its own text while it is on screen, so it is keyed by the project it is
    // for and by the name that project has saved. Switching projects (or the saved name
    // changing under it) builds a fresh field, so one project's text can never be shown against
    // another project's id, or posted to it.
    //
    // A `key` is only honoured among siblings in a list, so the one field is rendered as a list
    // of one.
    let key = format!("{project_id}/{initial}");
    rsx! {
        for key in [key] {
            ClientNameField {
                key: "{key}",
                project_id: project_id.clone(),
                initial: initial.clone(),
                disabled,
            }
        }
    }
}

#[component]
pub(super) fn ClientNameField(
    project_id: String,
    initial: String,
    #[props(default)] disabled: bool,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // A name that was typed and is not saved is there again when the field is back.
    let field = use_field(&project_id, CLIENT_NAME_FORM, || initial.clone());
    let mut name = field.text;
    let exports = use_hook(try_consume_context::<Exports>);
    // The name that is on its way to the server.
    let mut sending = use_signal(|| None::<String>);
    let blank = name.read().trim().is_empty();
    // When the field is left after an edit, and when it is left again after a refusal.
    let save = use_callback(move |()| {
        let value = name.peek().clone();
        let last = sending.peek().clone();
        if last.unwrap_or_else(|| field.saved.peek().clone()) == value {
            return;
        }
        sending.set(Some(value.clone()));
        let (folder, pid, sent) = (app_folder(), project_id.clone(), value.clone());
        let (exports, of_project) = (exports.clone(), project_id.clone());
        let say = move |saved: Result<(), String>| match saved {
            Ok(()) => {
                field.stored(value.clone());
                if let Some(exports) = &exports {
                    exports.client_name_changed(&of_project);
                }
                crate::toast::push_toast(
                    toasts,
                    crate::toast::ToastKind::Info,
                    "Client name saved.",
                );
            }
            Err(why) => crate::toast::push_toast(
                toasts,
                crate::toast::ToastKind::Error,
                format!("Client name: {why}"),
            ),
        };
        let (here, of) = (say.clone(), sent.clone());
        // The package carries the name: an export pressed right after it waits.
        crate::cockpit::tree::run_to_the_end_of(
            &project_id,
            async move { super::set_client_name(&folder, &pid, &sent).await },
            move |saved| {
                here(saved);
                if sending.peek().as_ref() == Some(&of) {
                    sending.set(None);
                }
            },
            say,
        );
    });
    rsx! {
        div {
            class: "audit-model-row inspection-client-row",
            label { class: "audit-model-label", r#for: "inspection-client-name", "Client name" }
            input {
                id: CLIENT_NAME,
                class: "audit-export-input",
                placeholder: "Required before export",
                value: "{name}",
                disabled,
                oninput: move |e| name.set(e.value()),
                onchange: move |_| save.call(()),
                onblur: move |_| save.call(()),
            }
            NotSavedLine { when: field.is_unsaved() && sending.read().is_none() }
            if blank {
                span { class: "section-hint",
                    "Required before export. It fills the confidentiality line on every page of the report and every sheet of the workbook."
                }
            }
        }
    }
}

/// Fetch the operator's triage log from `GET /api/projects/:id/triage-log.csv`: the CSV text on
/// success, else the server's message for a toast.
pub(in crate::cockpit) async fn fetch_triage_log(
    project_id: &str,
    inspection: Option<&str>,
) -> Result<String, ExportRefusal> {
    let url = format!(
        "{}/api/projects/{}/{}",
        crate::bff_base(),
        project_id,
        camerata_api_types::package_paths::TRIAGE_LOG_FILE,
    );
    let resp = reqwest::Client::new()
        .get(url)
        .query(&inspection_query(inspection))
        .send()
        .await
        .map_err(ExportRefusal::plain)?;
    if resp.status().is_success() {
        return resp.text().await.map_err(ExportRefusal::plain);
    }
    Err(ExportRefusal::of(resp, "The triage log could not be downloaded.").await)
}

/// The `data-control` mark of the triage log download button.
pub(in crate::cockpit) const DOWNLOAD_TRIAGE_LOG_MARK: &str = "download-triage-log";

/// The operator's files: working files for the person running the inspection, written outside the
/// client package. Today that is the triage log (per rule, what the AI pass proposed, what review
/// kept, held or threw out, and why). Internal working notes, not reviewed, not for the client.
#[component]
fn OperatorFiles(
    project_id: String,
    inspection: Option<String>,
    /// The panel's key-value check offer (#1005): a refusal for a missing record lands here.
    needs_check: Signal<Option<String>>,
) -> Element {
    let mut needs_check = needs_check;
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut loading = use_signal(|| false);
    rsx! {
        div { class: "operator-files",
            p { class: "section-label", "Operator files (internal, not part of the client package)" }
            button {
                class: "btn-edit-sm",
                "data-control": DOWNLOAD_TRIAGE_LOG_MARK,
                disabled: loading(),
                onclick: move |_| {
                    let pid = project_id.clone();
                    let inspection = inspection.clone();
                    loading.set(true);
                    spawn(async move {
                        let _guard = crate::loading::LoadingGuard::new();
                        match fetch_triage_log(&pid, inspection.as_deref()).await {
                            Ok(csv) => {
                                needs_check.set(None);
                                if save_csv("camerata-triage-log-INTERNAL.csv", csv).await {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Info,
                                        "Triage log saved.",
                                    );
                                }
                            }
                            Err(r) if r.key_value_check => needs_check.set(Some(r.message)),
                            Err(r) => crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Error,
                                r.message,
                            ),
                        }
                        loading.set(false);
                    });
                },
                if loading() { "Downloading\u{2026}" } else { "Download triage log" }
            }
        }
    }
}

/// How long an export waits for a decision that is being saved before it is refused.
pub(in crate::cockpit) const WRITES_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(400)
} else {
    std::time::Duration::from_secs(5)
};

/// The export button's `data-control` mark, for a test to press it.
pub(in crate::cockpit) const EXPORT_CONTROL: &str = "export-package";
/// The mark of the field for who prepared the package.
pub(in crate::cockpit) const PREPARED_BY: &str = "export-prepared-by";
/// The mark of the field for a summary of one's own.
pub(in crate::cockpit) const SUMMARY_OVERRIDE: &str = "export-summary";

/// The product-export panel: client-editable report framing (all optional) + a single export
/// button. The export reads the decisions stored for the project and the release gate refuses it
/// while any row needs a decision; the panel then shows one line and a button instead (see
/// `export_gate`), and the rows are marked in the triage table. The returned ZIP (curated PDF +
/// full Excel workbook + README) is saved via the same native-save-dialog idiom
/// `save_csv`/the deep-report panel use. What the package holds is explained in the panel's help
/// dialog, whose text is built from `camerata_ui_core::export_panel`.
///
/// Placed in the Onboard view right after the triage Process step, above the deep-tier
/// panel; see `ScanResults`.
#[component]
pub(in crate::cockpit) fn AuditReportExportPanel(
    project_id: String,
    dispositions: Signal<std::collections::HashMap<String, Disposition>>,
    /// The open project was asked for and there is none.
    #[props(default)]
    no_project: bool,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let heading = camerata_ui_core::export_panel::HEADING;
    let operator_project = project_id.clone();
    // The inspection the page shows (#790): the export, the gate and the triage log act on it.
    let opened = opened_inspection();
    let operator_inspection = opened.clone();
    let gate_inspection = opened.clone();
    // The app holds what an export says, by the inspection's own id: the export goes on when this
    // panel goes, and says nothing under another inspection (#1715).
    let exports = use_hook(|| try_consume_context::<Exports>().unwrap_or_default());
    let mut saved_id = use_saved_id(&exports, &project_id, opened.clone());
    let state = exports.of(&project_id, saved_id().as_deref());
    let ExportState {
        running,
        refusal: export_refusal,
        needs_check,
        words_left,
        ..
    } = state;
    use_reread_after_a_refusal(state);
    super::package_place::use_last_folder(exports.last_folder());
    let save = PackageSave::new(exports.last_folder(), state, toasts);
    // Which inspection's exports are on the screen; nobody's once the panel has gone.
    let on_screen = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(None)));
    on_screen.replace(Some(saved_id()));
    let texts = exports.texts(&project_id, opened.as_deref());
    let exports_left_over = exports.left_over(&project_id);
    let (mut project_title, mut prepared_by, mut summary_override) =
        (texts.title, texts.prepared_by, texts.summary);
    let check_project = project_id.clone();
    let (button_project, button_inspection) = (project_id.clone(), opened.clone());
    let gate_project = project_id.clone();
    let folder = use_app_folder();
    let export = Callback::new(move |()| {
        let pid = project_id.clone();
        let opened = opened.clone();
        let exports = exports.clone();
        let desk = try_consume_context::<DeskOnScreen>().and_then(|d| d.0.peek().clone());
        let desks = try_consume_context::<DecisionDesks>();
        let folder = folder.clone();
        let writes = try_consume_context::<crate::cockpit::tree::WritesOut>().unwrap_or_default();
        let pt = project_title();
        let pb = prepared_by();
        let so = summary_override();
        let pressed_with = dispositions.peek().clone();
        let panel = std::rc::Rc::downgrade(&on_screen);
        // Not a task of the panel: one of those would end with it, and the export with the task.
        dioxus::core::spawn_forever(async move {
            // Asked now: the latest inspection may be another one than when the panel was drawn. The
            // summary was not written for that one.
            let is_latest = opened.is_none();
            let inspection = super::running_export::saved_id(&pid, opened).await;
            let so = match &inspection {
                Some(id) if is_latest && exports.latest_is(&pid, id) => {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Info,
                        camerata_ui_core::export_panel::SUMMARY_STAYED,
                    );
                    String::new()
                }
                _ => so,
            };
            if let Ok(mut saved_id) = saved_id.try_write() {
                saved_id.clone_from(&inspection);
            }
            let state = exports.of(&pid, inspection.as_deref());
            let ExportState {
                mut running,
                refusal: mut export_refusal,
                mut refused,
                mut needs_check,
                mut words_left,
                waiting,
            } = state;
            if running.peek().is_some() {
                return;
            }
            let is_on_screen = || {
                let shown = panel.upgrade().and_then(|shown| shown.borrow().clone());
                shown.is_some_and(|shown| shown == inspection)
            };
            let save = PackageSave::new(exports.last_folder(), state, toasts);
            running.set(Some(Running::begun()));
            export_refusal.set(None);
            words_left.set(None);
            save.forget();
            let _guard = crate::loading::LoadingGuard::new();
            // What the screen has decided, or had when the button was pressed if it is gone.
            let decided = || {
                dispositions
                    .try_peek()
                    .map_or_else(|_| pressed_with.clone(), |now| now.clone())
            };
            let override_opt = if so.trim().is_empty() { None } else { Some(so) };
            // The export reads the decision store. Store what the screen has
            // changed first; whatever is still not stored is listed in the request
            // and the release gate refuses to export while any is. With the
            // decision state unknown nothing can be exported at all.
            let mut unsynced = Vec::new();
            // The table sends its decisions itself, and the queue has one only after it got no
            // answer. A package made meanwhile would not hold it.
            let mut saved = writes.over(&pid, WRITES_WAIT).await;
            let is_on_page = desk.is_some();
            let mut not_read = None;
            let to_read = match (desk, desks) {
                _ if !saved => None,
                (Some(desk), _) => Some((desk, Default::default())),
                // Saved inspections. An earlier one is told what waits too: the server knows what
                // was decided before the next one replaced it.
                (None, Some(desks)) if !pid.is_empty() => {
                    let found = desks.off_screen(&folder, &pid, toasts).await;
                    found.map_err(|why| not_read = Some(why)).ok()
                }
                _ => None,
            };
            if let Some((desk, waiting)) = to_read {
                if is_on_page
                    && desk.queue.availability()
                        == camerata_ui_core::decisions::Availability::Unknown
                {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        camerata_ui_core::decision_sync::UNKNOWN_BANNER,
                    );
                    running.set(None);
                    return;
                }
                // A decision that was taken back while it waited may have arrived since the last
                // read: only a read finds it, and it is taken back before the package is made.
                desk.read(&waiting).await;
                if desk.queue.availability() == camerata_ui_core::decisions::Availability::Live {
                    desk.store_once().await;
                    unsynced = match is_on_page {
                        true => desk.queue.unsynced(&decided()),
                        false => desk.queue.unsynced_here(),
                    };
                    saved = !writes.any(&pid);
                } else {
                    not_read = Some(camerata_ui_core::export_panel::DECISIONS_NOT_READ);
                }
                if !is_on_page {
                    // Nobody else sees to it here that what is left is sent again.
                    desk.store_what_waits();
                }
            }
            if let Some(why) = not_read {
                export_refusal.set(Some(why.to_string()));
                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why);
                running.set(None);
                return;
            }
            if !saved {
                let why = camerata_ui_core::export_panel::STILL_SAVING;
                export_refusal.set(Some(why.to_string()));
                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why);
                running.set(None);
                return;
            }
            let options = camerata_ui_core::product_export::ProductExportOptions {
                project_title: pt,
                prepared_by: pb,
                executive_summary_override: override_opt,
                unsynced_changes: unsynced,
            };
            let answer =
                export_and_tell(&pid, inspection.as_deref(), &decided(), &options, state).await;
            match answer {
                Ok(package) => {
                    needs_check.set(None);
                    running.set(Some(Running::Saving));
                    save.ask(pid, package).await;
                    if waiting.peek().is_some() && !is_on_screen() {
                        crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Warning,
                            camerata_ui_core::export_panel::NOT_SAVED_YET,
                        );
                    }
                }
                Err(r) => {
                    // The offer of the check stands in the panel; who has left it is told.
                    let is_told = !r.key_value_check || !is_on_screen();
                    if r.key_value_check {
                        needs_check.set(Some(r.message));
                    } else {
                        export_refusal.set(Some(r.message));
                    }
                    if is_told {
                        crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Error,
                            camerata_ui_core::export_panel::REFUSED_TOAST,
                        );
                    }
                    refused += 1;
                }
            }
            running.set(None);
        });
    });
    rsx! {
        div { class: "audit-export-panel",
            div { class: "export-heading",
                p { class: "section-label", "{heading}" }
                crate::cockpit::help::HelpButton {
                    topic: camerata_ui_core::help::export::export_topic(),
                }
            }
            div { class: "audit-export-fields",
                div { class: "audit-model-row",
                    label { class: "audit-model-label", "Project title" }
                    input {
                        class: "audit-export-input",
                        placeholder: "optional",
                        value: "{project_title}",
                        oninput: move |e| project_title.set(e.value()),
                    }
                }
                div { class: "audit-model-row",
                    label { class: "audit-model-label", "Prepared by" }
                    input {
                        id: PREPARED_BY,
                        "data-control": PREPARED_BY,
                        class: "audit-export-input",
                        placeholder: "optional",
                        value: "{prepared_by}",
                        oninput: move |e| prepared_by.set(e.value()),
                    }
                }
                div { class: "audit-model-row",
                    label { class: "audit-model-label", "Executive summary override" }
                    textarea {
                        id: SUMMARY_OVERRIDE,
                        "data-control": SUMMARY_OVERRIDE,
                        class: "audit-export-summary",
                        rows: "8",
                        placeholder: "Optional — leave blank for the auto-generated summary. A multi-sentence narrative that replaces the report's executive summary section verbatim.",
                        value: "{summary_override}",
                        oninput: move |e| summary_override.set(e.value()),
                    }
                }
            }
            crate::cockpit::kept_texts::SummariesLeftOver { summaries: exports_left_over }
            crate::cockpit::export_gate::PackageHoldsAll {}
            // The release gate refuses a package while a row needs a decision. When it does, the
            // button gives way to one line and a button; the rows are marked in the triage table.
            crate::cockpit::export_gate::ExportGateHost {
                project_id: gate_project.clone(),
                inspection: gate_inspection,
                no_project,
                crate::cockpit::export_words::ExportButton {
                    project_id: button_project,
                    inspection: button_inspection,
                    busy: running().is_some(),
                    export,
                }
            }
            if let Some(running) = running() {
                ExportProgressNote { running }
            }
            super::package_place::PackageInRepository { save }
            if let Some(left) = words_left() {
                crate::cockpit::export_words::WordsLeftNote { left }
            }
            super::key_value_check::KeyValueCheckOffer { project_id: check_project, refusal: needs_check }
            if let Some(refusal) = export_refusal() {
                // The whole answer, until the next export: a refusal can name dozens of places, more
                // than a message that goes away by itself can show.
                div { class: "export-refusal", role: "alert", id: "export-refusal",
                    p { class: "export-refusal-head", "{camerata_ui_core::export_panel::REFUSED_HEAD}" }
                    pre { class: "export-refusal-text", tabindex: "0", "{refusal}" }
                    OpenTheSetting { id: "export-open-setting", refusal: refusal.clone() }
                }
                for of in std::iter::once(gate_project.clone()) {
                    super::decision_desk::NotTakenBesideAnExport { key: "{of}", project_id: of }
                }
                super::ReinstallToolButton { id: "export-reinstall".to_string(), text: refusal }
            }
            OperatorFiles { project_id: operator_project, inspection: operator_inspection, needs_check }
        }
    }
}
