//! The projects home: project gate, home nav, project list, and export/import/delete.

use super::*;
use camerata_api_types::limits::ImportedLimits;
use camerata_api_types::project_inspections::InspectionsByProject;
use camerata_ui_core::app_nav::Landing;
use camerata_ui_core::project_inspection::{self, DraftDialog, InspectionStand};
use camerata_ui_core::project_search;

/// The `data-control` mark of the Create App name box, which the click test types into.
pub(super) const MARK_CREATE_APP_NAME: &str = "create-app-name";

/// The id of **Continue where you left off**, which has the keyboard when its window opens.
pub(super) const CONTINUE_PROJECT: &str = "continue-project";

/// The id of the button that opens the project `id`.
pub(super) fn open_button_id(id: &str) -> String {
    format!("open-project-{id}")
}

/// The search box over the project list, by its id and its `data-control` mark.
pub(super) const PROJECT_SEARCH: &str = "project-search";
pub(super) const CLEAR_PROJECT_SEARCH: &str = "project-search-clear";

/// What is in the search box. It is above the home, so it is there after a project was open; a
/// restart begins with an empty box.
#[derive(Clone, Copy)]
pub(super) struct ProjectSearch(pub Signal<String>);

/// Which surface the projects-home navbar is showing. The home screen exposes only the
/// project-INDEPENDENT surfaces (Docs + global Settings) alongside the project list, so docs and
/// the global settings (credentials, the global chat-assistant model, Bombe) are reachable before
/// any project exists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum HomeView {
    /// The project list (pick / create / import).
    Projects,
    /// The in-app docs viewer (project-independent).
    Docs,
    /// Global-only settings (credentials, chat-assistant model, Bombe).
    Settings,
}

/// Outcome of an export attempt. `Cancelled` (the user dismissed the Save dialog)
/// is distinct from `Failed` (network / non-2xx / write error) so the caller can
/// toast only on real failures.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportOutcome {
    Saved,
    Cancelled,
    Failed,
}

/// Export a project as a JSON file (native save dialog).
async fn export_project_json(id: &str, name: &str) -> ExportOutcome {
    let Ok(resp) = reqwest::get(format!("{}/api/projects/{}/export", crate::bff_base(), id)).await
    else {
        return ExportOutcome::Failed;
    };
    // A 404/500 still has a body; writing it would produce a corrupt "successful"
    // export. Reject non-2xx before opening the Save dialog.
    if !resp.status().is_success() {
        return ExportOutcome::Failed;
    }
    let Ok(text) = resp.text().await else {
        return ExportOutcome::Failed;
    };
    // Slug the project name for the filename: lowercase, spaces → hyphens, strip non-alnum.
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
        SaveOutcome::Saved => ExportOutcome::Saved,
        SaveOutcome::Failed => ExportOutcome::Failed,
        SaveOutcome::Cancelled => ExportOutcome::Cancelled,
    }
}

/// Result of an import attempt (first pass with `overwrite: false`).
#[derive(Clone, PartialEq)]
pub(super) enum ImportResult {
    /// The project was created or silently overwritten; the returned project is active.
    /// Boxed: `ProjectView` is far larger than every other variant. Carries what the import did
    /// with the Run limits in the file (#877), when the server said.
    Imported(Box<ProjectView>, Option<ImportedLimits>),
    /// A project with the same name already exists; the user must confirm before we overwrite.
    /// Holds the name for display and the raw JSON body to re-POST with `overwrite: true`.
    Conflict { name: String, payload: String },
    /// The server read the file and refused it. Holds the server's own sentence (for example
    /// the Loop guard outside 1 to 20), which the toast shows as it is.
    Refused(String),
    /// Something went wrong before the server could answer (unreadable file, network, parse).
    Failed,
    /// The user dismissed the file picker; no error, nothing to report.
    Cancelled,
}

/// The toast after an import: that it is done, the Run limits it brought in and the ones each
/// machine keeps (#877), and what to do next.
pub(super) fn imported_toast(limits: Option<&ImportedLimits>) -> String {
    match limits {
        Some(limits) => format!(
            "Imported. {} Resolve the repo paths in the Rules view.",
            limits.summary()
        ),
        None => "Imported. Resolve the repo paths in the Rules view.".to_string(),
    }
}

/// How long the toast after an import stays (#1010). An overwrite that changed limits lists every
/// one of them, and that list stays until the person dismisses it, so a long one cannot close
/// before it is read. Every other import toast (a new project, an overwrite that changed nothing)
/// closes on the shared timer.
pub(super) fn imported_toast_life(limits: Option<&ImportedLimits>) -> crate::toast::ToastLife {
    match limits {
        Some(limits) if limits.overwrite && !limits.brought_in.is_empty() => {
            crate::toast::ToastLife::UntilDismissed
        }
        _ => crate::toast::ToastLife::Timed,
    }
}

/// Remove a project from the list by id. This does not delete its data: the server refuses
/// while the project still holds any, and `Err` carries the server's sentence for that (or a
/// generic one when the server could not be reached).
pub(super) async fn delete_project(folder: &AppFolder, id: &str) -> Result<(), String> {
    let request =
        reqwest::Client::new().delete(format!("{}/api/projects/{}", crate::bff_base(), id));
    let resp = sent(folder, request)
        .await
        .map_err(|why| format!("The project was not removed from the list: {why}"))?;
    if resp.status().is_success() {
        return Ok(());
    }
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    Err(body
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("Could not remove the project from the list.")
        .to_string())
}

/// Clear a project's onboarded marker (keeping its repos and ruleset) so it can be
/// re-scanned from a clean slate. It drops the project's saved draft too. `Err` says why nothing
/// was reset.
async fn reset_project_onboarding(folder: &AppFolder, id: &str) -> Result<(), String> {
    let request = reqwest::Client::new().post(format!(
        "{}/api/projects/{}/reset-onboarding",
        crate::bff_base(),
        id
    ));
    let refused = match sent(folder, request).await {
        Ok(resp) if resp.status().is_success() => return Ok(()),
        Ok(resp) => {
            let status = resp.status();
            let answer: serde_json::Value = resp.json().await.unwrap_or_default();
            let why = answer["message"].as_str().map(str::to_string);
            why.unwrap_or_else(|| format!("the server answered {status}."))
        }
        Err(why) => why,
    };
    Err(format!("Onboarding was not reset: {refused}"))
}

/// Ask the server to create a new app (`POST /api/apps`). A delivery refusal on a client
/// engagement is `Delivery::Refused` with the owner's notice; a created app or a from-scratch
/// answer is `Done(Ok(..))` (the caller reads `strategy` and `reason` from the value); any other
/// answer that says why is `Done(Err(message))` with the server's reason; an answer without one
/// and a network failure are `Failed`.
async fn create_app_api(
    folder: &AppFolder,
    name: &str,
) -> crate::delivery_notice::Delivery<Result<serde_json::Value, String>> {
    use crate::delivery_notice::Delivery;
    let answer: Option<serde_json::Value> = async {
        let request = reqwest::Client::new()
            .post(format!("{}/api/apps", crate::bff_base()))
            .json(&serde_json::json!({ "name": name, "description": "" }));
        sent(folder, request).await.ok()?.json().await.ok()
    }
    .await;
    let Some(v) = answer else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
            Some(Ok(v.clone()))
        } else {
            v.get("message")
                .and_then(|m| m.as_str())
                .filter(|m| !m.trim().is_empty())
                .map(|m| Err(m.to_string()))
        }
    })
}

/// Open a file picker, read the JSON, and POST it to the import endpoint with
/// `overwrite: false`. Returns `ImportResult` so the caller can decide whether to
/// prompt for overwrite confirmation.
async fn import_project_json(folder: &AppFolder) -> ImportResult {
    let Some(file) = camerata_ui::platform::current()
        .pick_file("JSON", &["json"])
        .await
    else {
        return ImportResult::Cancelled;
    };
    let Ok(raw) = String::from_utf8(file.bytes) else {
        return ImportResult::Failed;
    };
    import_project_payload(folder, &raw, false).await
}

/// POST `payload` to /api/projects/import with the given `overwrite` flag. Shared by
/// the first-pass attempt and the confirmed overwrite.
pub(super) async fn import_project_payload(
    folder: &AppFolder,
    payload: &str,
    overwrite: bool,
) -> ImportResult {
    // Merge the `overwrite` flag into the payload without re-parsing the whole doc:
    // parse into a Value, set the flag, then re-serialise.
    let mut body: serde_json::Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return ImportResult::Failed,
    };
    if let Some(obj) = body.as_object_mut() {
        obj.insert("overwrite".to_string(), serde_json::Value::Bool(overwrite));
    }
    let Ok(body_str) = serde_json::to_string(&body) else {
        return ImportResult::Failed;
    };
    let request = reqwest::Client::new()
        .post(format!("{}/api/projects/import", crate::bff_base()))
        .header("content-type", "application/json")
        .body(body_str);
    let resp = match sent(folder, request).await {
        Ok(resp) => resp,
        Err(why) => return ImportResult::Refused(format!("Nothing was imported: {why}")),
    };
    let Ok(v) = resp.json::<serde_json::Value>().await else {
        return ImportResult::Failed;
    };
    if v.get("conflict").and_then(|b| b.as_bool()).unwrap_or(false) {
        let name = v
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();
        ImportResult::Conflict {
            name,
            payload: payload.to_string(),
        }
    } else if v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
        match serde_json::from_value::<ProjectView>(v.get("project").cloned().unwrap_or_default()) {
            Ok(p) => ImportResult::Imported(
                Box::new(p),
                v.get("limits")
                    .cloned()
                    .and_then(|l| serde_json::from_value::<ImportedLimits>(l).ok()),
            ),
            Err(_) => ImportResult::Failed,
        }
    } else {
        match v.get("message").and_then(|m| m.as_str()) {
            Some(m) if !m.trim().is_empty() => ImportResult::Refused(m.to_string()),
            _ => ImportResult::Failed,
        }
    }
}

/// The projects-home shell: a LIMITED navbar (Projects · Docs · Settings + the usage meter) over
/// the project-independent surfaces, so Docs and the GLOBAL settings are reachable before any
/// project exists. The project list itself is [`ProjectsHome`]; an open project has a menu instead.
#[component]
pub(super) fn ProjectGate() -> Element {
    let home_view = use_signal(|| HomeView::Projects);
    use_context_provider(|| home_view);
    rsx! {
        div { class: "cockpit",
            HomeNav { home_view }
            match home_view() {
                // The project list owns its own scroll (.project-gate) so it sits directly under
                // the nav; Docs/Settings render .page and need the tinted cockpit-scroll wrapper.
                HomeView::Projects => rsx! { ProjectsHome {} },
                HomeView::Docs => rsx! { div { class: "cockpit-scroll", DocsView {} } },
                HomeView::Settings => rsx! {
                    div { class: "cockpit-scroll", SettingsView { global_only: true } }
                },
            }
        }
    }
}

/// The projects-home navbar: only the project-INDEPENDENT tabs (Docs + global Settings) plus the
/// always-on usage meter (token cost), so they work before any project is open.
#[component]
pub(super) fn HomeNav(home_view: Signal<HomeView>) -> Element {
    let mut hv = home_view;
    let cls = |v: HomeView| {
        if hv() == v {
            "cockpit-nav-tab on"
        } else {
            "cockpit-nav-tab"
        }
    };
    rsx! {
        div { class: "cockpit-nav",
            button {
                class: cls(HomeView::Projects),
                onclick: move |_| hv.set(HomeView::Projects),
                "Projects"
            }
            button {
                class: cls(HomeView::Docs),
                onclick: move |_| hv.set(HomeView::Docs),
                "Docs"
            }
            // No `data-tour` here: the walkthrough's backend step is about the Settings tab INSIDE
            // a project, and a click on this one (before any project is open) must not advance it.
            button {
                class: cls(HomeView::Settings),
                onclick: move |_| hv.set(HomeView::Settings),
                "Settings"
            }
            div { class: "top-bar-end",
                super::run_chip::RunChips {}
                UsageMeter {}
            }
        }
    }
}

/// How far the inspections of every project have come: one request that answers counts only.
async fn read_inspections() -> Result<InspectionsByProject, ()> {
    let url = format!("{}/api/projects/inspections", crate::bff_base());
    let answer = reqwest::get(url)
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(drop)?;
    answer.json().await.map_err(drop)
}

/// How many repositories a project's card counts, the words of its badge and the badge's class.
/// `read` is `None` while the inspections are being read.
fn card_words(
    p: &ProjectView,
    read: Option<&Result<InspectionsByProject, ()>>,
) -> (usize, String, &'static str) {
    let of = read.and_then(|r| r.as_ref().ok()?.get(&p.id));
    let repos = project_inspection::repo_count(p.repos.len(), of);
    let n_on = p.onboarded.iter().filter(|r| p.repos.contains(r)).count();
    let total = p.repos.len();
    if total > 0 && n_on == total {
        return (repos, "✓ onboarded".to_string(), "pg-onboard-badge done");
    }
    if n_on > 0 {
        return (
            repos,
            format!("{n_on}/{total} onboarded"),
            "pg-onboard-badge",
        );
    }
    match (read, of.and_then(InspectionStand::of)) {
        (_, Some(stand)) => (
            repos,
            stand.badge().to_string(),
            if stand == InspectionStand::Complete {
                "pg-onboard-badge done"
            } else {
                "pg-onboard-badge"
            },
        ),
        (None, None) => (
            repos,
            project_inspection::READING.to_string(),
            "pg-onboard-badge",
        ),
        (Some(Err(_)), None) => (
            repos,
            project_inspection::UNREADABLE.to_string(),
            "pg-onboard-badge",
        ),
        (Some(Ok(_)), None) => (
            repos,
            project_inspection::NOT_ONBOARDED.to_string(),
            "pg-onboard-badge",
        ),
    }
}

/// The project list (pick / create / import), rendered inside [`ProjectGate`]'s shell. Nothing
/// project-scoped is reachable until one is opened.
#[component]
pub(super) fn ProjectsHome() -> Element {
    let mut screen = use_context::<Signal<CockpitScreen>>();
    let mut refresh = use_signal(|| 0u32);
    let projects = use_resource(move || {
        let _ = refresh();
        async move { fetch_projects().await }
    });
    // The inspections of every project: a project holds no repository until its onboarding is
    // completed, so its card reads what was inspected from here. Read again with the list.
    let inspections = use_resource(move || {
        let _ = refresh();
        read_inspections()
    });
    let own_search = use_signal(String::new);
    let mut search = try_use_context::<ProjectSearch>().map_or(own_search, |kept| kept.0);
    let mut clear_search = move || {
        search.set(String::new());
        super::viewer::focus_element_in_place(PROJECT_SEARCH);
    };
    let mut new_name = use_signal(String::new);
    let mut new_app_name = use_signal(String::new);
    // The delivery notice under Create App, cleared on the next click (#1097).
    let mut app_notice = use_signal(|| Option::<String>::None);
    // True while a Create App request is out, so a second press sends nothing.
    let mut creating_app = use_signal(|| false);
    // The home's own tab, where the notice's link goes: there is no cockpit view here. `None`
    // when the list is mounted alone.
    let home_view = try_consume_context::<Signal<HomeView>>();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    // The project id awaiting a delete confirm (two-click, with a warning toast).
    let mut pending_delete = use_signal(|| Option::<String>::None);
    // The project id awaiting a reset-onboarding confirm (two-click, with a warning toast) —
    // mirrors `pending_delete` but clears the onboarded marker instead of the whole project.
    let mut pending_reset = use_signal(|| Option::<String>::None);
    // An import that hit a name collision: holds (project name, raw JSON payload).
    // While set, a confirm modal is visible.
    let mut pending_import_overwrite = use_signal(|| Option::<(String, String)>::None);
    // A variable, not a literal, so the attribute is set at run time (tests find it).
    let import_mark = "import-project";
    let overwrite_mark = "import-overwrite";
    // True when the just-opened project has an in-progress onboarding draft: show the
    // "continue or set up a new inspection" prompt before entering (the project is already active on
    // the server, so the draft endpoints are scoped to it).
    // With the project go what the dialog says and whether its inspection is complete, both read
    // when the project was opened.
    let mut resume_prompt = use_signal(|| Option::<(String, DraftDialog, bool)>::None);
    // Setting up a new inspection throws the draft away, so it asks once more: true after the first press.
    let mut start_over_armed = use_signal(|| false);
    let folder = use_app_folder();
    // What the window keeps of a project's inspection goes with its saved draft.
    let kept_above = use_kept_above();
    let (folder_create, folder_import) = (folder.clone(), folder.clone());
    let folder_app = folder.clone();
    // Distinguish "still fetching" (outer None) from "resolved, no projects"
    // (Some(empty)). Without this the home flashes "No projects yet" for ~2.5s
    // on launch while the resource is pending.
    // Back from a project, its Open button has the focus as soon as the list is there.
    let coming_back = try_use_context::<super::top_bar::ComingBack>();
    use_effect(move || {
        if projects.read().is_none() {
            return;
        }
        let Some(mut back) = coming_back else {
            return;
        };
        let from = match &*back.0.peek() {
            Some(Landing::ProjectCard(id)) => open_button_id(id.as_str()),
            _ => return,
        };
        back.0.set(None);
        super::viewer::focus_element_in_place(&from);
    });
    let loading = projects.read().is_none();
    let list = projects.read().clone().flatten().unwrap_or_default();
    let found: Vec<&ProjectView> = list
        .iter()
        .filter(|p| project_search::matches(&p.name, &search.read()))
        .collect();

    rsx! {
        // Overwrite-confirm modal — shown when an import collides with an existing name.
        if let Some((ref conflict_name, ref conflict_payload)) = pending_import_overwrite() {
            {
                let conflict_name = conflict_name.clone();
                let conflict_payload = conflict_payload.clone();
                let folder_overwrite = folder.clone();
                let kept_above = kept_above.clone();
                rsx! {
                    div { class: "rule-modal-overlay", onclick: move |_| pending_import_overwrite.set(None),
                        div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                            crate::cockpit::esc::EscLayer { on_close: move |()| pending_import_overwrite.set(None) }
                            div { class: "rule-modal-head",
                                span { class: "rule-modal-id", "Overwrite project?" }
                                button {
                                    class: "rule-modal-close",
                                    onclick: move |_| pending_import_overwrite.set(None),
                                    "\u{2715}"
                                }
                            }
                            p { class: "rule-modal-detail",
                                "A project named \u{201c}{conflict_name}\u{201d} already exists. \
                                 Overwriting will replace its repos, ruleset, and onboarded state \
                                 but keep its id. This cannot be undone."
                            }
                            div { class: "onboard-leave-actions",
                                button {
                                    class: "btn-edit-sm",
                                    onclick: move |_| pending_import_overwrite.set(None),
                                    "Cancel"
                                }
                                button {
                                    class: "btn-edit-sm pg-btn-danger",
                                    "data-test": overwrite_mark,
                                    onclick: move |_| {
                                        pending_import_overwrite.set(None);
                                        let (folder, payload) = (folder_overwrite.clone(), conflict_payload.clone());
                                        let kept_above = kept_above.clone();
                                        spawn(async move {
                                            match import_project_payload(&folder, &payload, true).await {
                                                ImportResult::Imported(p, limits) => {
                                                    kept_above.set_up_anew(&p.id);
                                                    // Set the imported project active so the
                                                    // cockpit and chat ground on it.
                                                    let _ = set_active_project(&folder, &p.id).await;
                                                    crate::toast::push_toast_with(toasts, crate::toast::ToastKind::Info, imported_toast(limits.as_ref()), imported_toast_life(limits.as_ref()));
                                                    refresh += 1;
                                                    screen.set(CockpitScreen::InProject);
                                                }
                                                ImportResult::Refused(why) => {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why);
                                                }
                                                _ => {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Import failed.");
                                                }
                                            }
                                        });
                                    },
                                    "Overwrite"
                                }
                            }
                        }
                    }
                }
            }
        }

        // Resume-onboarding prompt — shown when an opened project has an in-progress draft.
        if let Some((project, dialog, finished)) = resume_prompt() {
            {
                // A variable, not a literal, so the attribute is set at run time (tests find it).
                let continue_mark = "continue-onboarding";
                let start_over_mark = "start-over";
                let (folder, kept_above) = (folder.clone(), kept_above.clone());
                let back_to = open_button_id(&project);
                rsx! {
            div { class: "rule-modal-overlay",
                div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                    crate::cockpit::esc::EscLayer {
                        on_close: move |()| {
                            // Neither answer: the project stays closed and its draft as it was.
                            start_over_armed.set(false);
                            resume_prompt.set(None);
                            super::viewer::focus_element(&back_to);
                        },
                    }
                    div { class: "rule-modal-head",
                        span { class: "rule-modal-id", "{dialog.heading}" }
                    }
                    p { class: "rule-modal-detail", "{dialog.stand}" }
                    p { class: "rule-modal-detail", "{project_inspection::START_OVER}" }
                    div { class: "onboard-leave-actions",
                        button {
                            // Quiet, and apart from the way on: it throws the draft away.
                            class: "btn-secondary danger onboard-leave-apart",
                            "data-test": start_over_mark,
                            onclick: move |_| {
                                if !start_over_armed() {
                                    start_over_armed.set(true);
                                    return;
                                }
                                start_over_armed.set(false);
                                let (folder, project) = (folder.clone(), project.clone());
                                let kept_above = kept_above.clone();
                                spawn(async move {
                                    // Discard the saved draft, then enter for a fresh onboarding.
                                    if let Err(why) = clear_onboarding_draft(&folder, &project).await {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why);
                                        return;
                                    }
                                    kept_above.set_up_anew(&project);
                                    resume_prompt.set(None);
                                    screen.set(CockpitScreen::InProject);
                                });
                            },
                            if start_over_armed() { {project_inspection::SET_UP_ANEW_CONFIRM} } else { {project_inspection::SET_UP_ANEW} }
                        }
                        button {
                            id: CONTINUE_PROJECT,
                            class: "btn-run",
                            "data-test": continue_mark,
                            // The keyboard was on **Open** under this window.
                            onmounted: move |_| super::viewer::focus_element(CONTINUE_PROJECT),
                            onclick: move |_| {
                                // Keep the draft; OnboardView restores it when opened.
                                resume_prompt.set(None);
                                *super::tree::OPEN_AT_TABLE.write() = finished;
                                screen.set(CockpitScreen::InProject);
                            },
                            "Continue where you left off"
                        }
                    }
                }
            }
                }
            }
        }

        div { class: "project-gate",
            div { class: "pg-inner",
                p { class: "eyebrow", "Camerata" }
                h1 { class: "h1", "Your projects" }
                p { class: "lede", "A project is the container for everything — its repos, ruleset, baseline, and workspace. Open one to begin, or create a new one." }
                // The one-time first-launch offer of the guided inspection (no projects yet).
                crate::walkthrough::WalkthroughOffer {
                    projects: if loading { None } else { Some(list.len()) },
                }

                if loading {
                    p { class: "pg-empty", "Loading projects\u{2026}" }
                } else if list.is_empty() {
                    p { class: "pg-empty", "No projects yet. Create one below to begin." }
                } else {
                    p { class: "pg-count", role: "status", "data-test": "project-count",
                        {project_search::count_line(found.len(), list.len())}
                    }
                    input {
                        id: PROJECT_SEARCH,
                        "data-esc": crate::cockpit::esc::KEEPS_ESC_WITH_TEXT,
                        class: "addressee-input pg-search",
                        "data-control": PROJECT_SEARCH,
                        r#type: "text",
                        placeholder: "Search projects",
                        "aria-label": "Search projects",
                        value: "{search}",
                        oninput: move |e| search.set(e.value()),
                        onkeydown: move |e| {
                            // An empty box has no use for Esc and leaves it to what is around it.
                            if e.key() == Key::Escape && !search.peek().is_empty() {
                                e.prevent_default();
                                e.stop_propagation();
                                clear_search();
                            }
                        },
                    }
                    if found.is_empty() {
                        div { class: "pg-no-match",
                            p { class: "pg-empty", {project_search::no_match(&search.read())} }
                            button {
                                class: "pg-btn-secondary",
                                "data-control": CLEAR_PROJECT_SEARCH,
                                onclick: move |_| clear_search(),
                                "Clear search"
                            }
                        }
                    }
                    div { class: "pg-list",
                        for p in found {
                            {
                                let id_export = p.id.clone();
                                let name_export = p.name.clone();
                                let id_open = p.id.clone();
                                let id_del = p.id.clone();
                                let name_del = p.name.clone();
                                let id_reset = p.id.clone();
                                let (folder_reset, folder_del, folder_open) =
                                    (folder.clone(), folder.clone(), folder.clone());
                                let reset_mark = "reset-onboarding";
                                let has_onboarded = !p.onboarded.is_empty();
                                let (n_repos, badge, badge_class) = card_words(
                                    p,
                                    inspections.read().as_ref(),
                                );
                                let is_pending = pending_delete().as_deref() == Some(p.id.as_str());
                                let remove_mark = "remove-from-list";
                                let open_mark = "open-project";
                                let is_pending_reset = pending_reset().as_deref() == Some(p.id.as_str());
                                rsx! {
                                    div { class: "pg-card", key: "{p.id}",
                                        div { class: "pg-card-main",
                                            span { class: "pg-card-name", "{p.name}" }
                                            span { class: "pg-card-meta", "{n_repos} repo(s) · {p.ruleset.selections.len()} repo-rules" }
                                            span { class: "{badge_class}", "{badge}" }
                                        }
                                        div { class: "pg-card-actions",
                                            button {
                                                class: "pg-btn-secondary",
                                                onclick: move |_| {
                                                    let id = id_export.clone();
                                                    let name = name_export.clone();
                                                    spawn(async move {
                                                        if export_project_json(&id, &name).await == ExportOutcome::Failed {
                                                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Export failed.");
                                                        }
                                                    });
                                                },
                                                "Export"
                                            }
                                            if has_onboarded {
                                                button {
                                                    class: if is_pending_reset { "pg-btn-secondary confirm" } else { "pg-btn-secondary" },
                                                    "data-test": reset_mark,
                                                    onclick: move |_| {
                                                        let (folder, id) = (folder_reset.clone(), id_reset.clone());
                                                        if pending_reset().as_deref() == Some(id.as_str()) {
                                                            // Second click — reset.
                                                            pending_reset.set(None);
                                                            spawn(async move {
                                                                match reset_project_onboarding(&folder, &id).await {
                                                                    Ok(()) => {
                                                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Onboarding reset. Rescan when ready.");
                                                                        refresh += 1;
                                                                    }
                                                                    Err(why) => crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why),
                                                                }
                                                            });
                                                        } else {
                                                            // First click — warn + arm the confirm.
                                                            pending_reset.set(Some(id));
                                                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Click Confirm to reset onboarding for this project. This clears the onboarded state so you can rescan. Your repos and ruleset are kept.");
                                                        }
                                                    },
                                                    if is_pending_reset { "Confirm reset" } else { "Reset onboarding" }
                                                }
                                            }
                                            button {
                                                class: if is_pending { "pg-btn-danger confirm" } else { "pg-btn-danger" },
                                                "data-test": remove_mark,
                                                onclick: move |_| {
                                                    let (folder, id) = (folder_del.clone(), id_del.clone());
                                                    if pending_delete().as_deref() == Some(id.as_str()) {
                                                        // Second click — delete.
                                                        pending_delete.set(None);
                                                        spawn(async move {
                                                            match delete_project(&folder, &id).await {
                                                                Ok(()) => {
                                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Project removed from the list.");
                                                                    refresh += 1;
                                                                }
                                                                Err(message) => {
                                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, message);
                                                                }
                                                            }
                                                        });
                                                    } else {
                                                        // First click — warn + arm the confirm.
                                                        pending_delete.set(Some(id));
                                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, format!("Click Confirm to remove \u{201c}{name_del}\u{201d} from the list. This does not delete its data on this machine."));
                                                    }
                                                },
                                                if is_pending { "Confirm remove" } else { "Remove from list" }
                                            }
                                            button {
                                                id: open_button_id(&p.id),
                                                class: "btn-run",
                                                "data-test": open_mark,
                                                onclick: move |_| {
                                                    let (folder, id) = (folder_open.clone(), id_open.clone());
                                                    spawn(async move {
                                                        if set_active_project(&folder, &id).await {
                                                            // If this project has an in-progress onboarding
                                                            // draft (server scopes the draft to the now-active
                                                            // project), ask before entering instead of silently
                                                            // resuming. Otherwise go straight in.
                                                            match load_onboarding_draft(&folder).await {
                                                                Ok(Some(_)) => {
                                                                    // Read before the dialog opens: what the list
                                                                    // read may be from before an inspection.
                                                                    let now = read_inspections().await.unwrap_or_default();
                                                                    start_over_armed.set(false);
                                                                    let of = now.get(&id);
                                                                    let finished = of.and_then(InspectionStand::of)
                                                                        == Some(InspectionStand::Complete);
                                                                    let dialog = DraftDialog::of(of);
                                                                    resume_prompt.set(Some((id, dialog, finished)));
                                                                }
                                                                Ok(None) => screen.set(CockpitScreen::InProject),
                                                                Err(message) => {
                                                                    // A draft that cannot be read is said out
                                                                    // loud, then the project opens as it would
                                                                    // with none; the file is left as it is.
                                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, message.message);
                                                                    screen.set(CockpitScreen::InProject);
                                                                }
                                                            }
                                                        } else {
                                                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not open the project.");
                                                        }
                                                    });
                                                },
                                                "Open"
                                            }
                                        }
                                        crate::delete_project_ui::ProjectDangerZone {
                                            project_id: p.id.clone(),
                                            project_name: p.name.clone(),
                                            on_changed: move |_| refresh += 1,
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                div {
                    class: "pg-create",
                    // The walkthrough's first step points here.
                    "data-tour": camerata_ui_core::walkthrough::target::PROJECT_NEW,
                    p { class: "section-label", "Create a project" }
                    p { class: "section-hint", "A project starts empty — just a name. You add repos, rules, and everything else from inside it (the way an Azure resource group works)." }
                    div { class: "pg-create-row",
                        input { class: "addressee-input", placeholder: "project name", value: "{new_name}", oninput: move |e| new_name.set(e.value()) }
                        button {
                            class: "btn-run",
                            onclick: move |_| {
                                let (folder, name) = (folder_create.clone(), new_name());
                                if name.trim().is_empty() { return; }
                                spawn(async move {
                                    if let Some(p) = create_project(&folder, &name, Vec::new()).await {
                                        // Newly-created project: set it active so chat grounds on it.
                                        let _ = set_active_project(&folder, &p.id).await;
                                        screen.set(CockpitScreen::InProject);
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not create the project.");
                                    }
                                });
                            },
                            "Create & open"
                        }
                    }
                    button {
                        class: "btn-edit-sm pg-import",
                        "data-test": import_mark,
                        onclick: move |_| {
                            let folder = folder_import.clone();
                            spawn(async move {
                                match import_project_json(&folder).await {
                                    ImportResult::Imported(p, limits) => {
                                        // Set the imported project active so the cockpit and
                                        // chat ground on it (mirrors the "Open" button path).
                                        let _ = set_active_project(&folder, &p.id).await;
                                        crate::toast::push_toast_with(toasts, crate::toast::ToastKind::Info, imported_toast(limits.as_ref()), imported_toast_life(limits.as_ref()));
                                        refresh += 1;
                                        screen.set(CockpitScreen::InProject);
                                    }
                                    ImportResult::Conflict { name, payload } => {
                                        pending_import_overwrite.set(Some((name, payload)));
                                    }
                                    ImportResult::Refused(why) => {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, why);
                                    }
                                    ImportResult::Failed => {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Import failed.");
                                    }
                                    ImportResult::Cancelled => {}
                                }
                            });
                        },
                        "Import project (JSON)…"
                    }
                }

                if crate::features::on(crate::features::Feature::CreateApp) {
                div {
                    class: "pg-create",
                    p { class: "section-label", "Create an app" }
                    p { class: "section-hint", "Create a new app and its own project. On a client engagement the server refuses it and nothing is sent." }
                    div { class: "pg-create-row",
                        input {
                            class: "addressee-input",
                            placeholder: "app name",
                            "data-control": MARK_CREATE_APP_NAME,
                            value: "{new_app_name}",
                            oninput: move |e| new_app_name.set(e.value()),
                        }
                        div { class: "delivery-control",
                            button {
                                class: "btn-run",
                                "data-control": crate::delivery_notice::CTRL_CREATE_APP,
                                disabled: creating_app(),
                                onclick: move |_| {
                                    let name = new_app_name().trim().to_string();
                                    let folder = folder_app.clone();
                                    if name.is_empty() || creating_app() { return; }
                                    app_notice.set(None);
                                    creating_app.set(true);
                                    spawn(async move {
                                        let answer = create_app_api(&folder, &name).await;
                                        creating_app.set(false);
                                        match answer {
                                            crate::delivery_notice::Delivery::Done(Ok(answer)) => {
                                                // A from-scratch answer created nothing: show the
                                                // server's reason instead of claiming a creation.
                                                if answer.get("strategy").and_then(|s| s.as_str()) == Some("from_scratch") {
                                                    let reason = answer
                                                        .get("reason")
                                                        .and_then(|r| r.as_str())
                                                        .map(str::trim)
                                                        .filter(|r| !r.is_empty());
                                                    match reason {
                                                        Some(reason) => crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, reason.to_string()),
                                                        None => crate::toast::push_toast(
                                                            toasts,
                                                            crate::toast::ToastKind::Error,
                                                            "Could not create the app.",
                                                        ),
                                                    }
                                                } else {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Created {name}."));
                                                    refresh += 1;
                                                }
                                            }
                                            crate::delivery_notice::Delivery::Done(Err(reason)) => {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, reason);
                                            }
                                            crate::delivery_notice::Delivery::Refused(notice) => app_notice.set(Some(notice)),
                                            crate::delivery_notice::Delivery::Failed => crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Error,
                                                "Could not create the app.",
                                            ),
                                        }
                                    });
                                },
                                if creating_app() { "Creating…" } else { "Create App" }
                            }
                            if let Some(notice) = app_notice() {
                                crate::delivery_notice::DeliveryNotice {
                                    notice,
                                    control: crate::delivery_notice::CTRL_CREATE_APP.to_string(),
                                    on_link: move |_| {
                                        if let Some(mut view) = home_view {
                                            view.set(HomeView::Docs);
                                        }
                                    },
                                }
                            }
                        }
                    }
                }
                }

                // Saved command line runs no project lists (#906), with their Delete source.
                super::outside_runs::OutsideRunsPanel {
                    projects: list.iter().map(|p| (p.id.clone(), p.name.clone())).collect::<Vec<_>>(),
                }
            }
        }
    }
}
