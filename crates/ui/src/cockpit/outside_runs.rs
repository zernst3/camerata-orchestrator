//! The Projects home's list of saved runs that sit outside every project (#906, #997).
//!
//! A run of `camerata inspect` over folders no project holds, or a pass of `camerata
//! repeatability`, has no row under any project, so its Claude Code session files (their prompts
//! hold the client's source) could be removed only with `camerata run delete-source` for an id
//! the operator had to know. This panel lists those runs (`GET /api/inspections/outside`): when
//! each started, its repositories, its backend and whether its session files remain. Each row
//! offers the run-level "Delete source" (the saved runs' own [`RunDeleteSource`], with the same
//! confirmation and result line, which match the command line's) and "Import into a project"
//! (`POST /api/inspections/:id/import`, the command line's import). After a delete the list is
//! read again, so the row says what is left; an imported run leaves the list and its result line
//! stays above it. The panel renders nothing when there is no such run or the server cannot be
//! reached.

use super::saved_inspections::RunDeleteSource;
use camerata_ui_core::outside_runs::{
    OutsideRun, OutsideRuns, HEADING, INTO_THIS_PROJECT, LEDE, MATCHING_PROJECT,
};
use dioxus::prelude::*;

/// The runs outside every project, newest first. Empty when the server cannot be reached or
/// answers anything else: the panel then shows nothing rather than a false alarm.
pub(super) async fn fetch_outside_runs() -> Vec<OutsideRun> {
    let Ok(resp) = reqwest::get(format!("{}/api/inspections/outside", crate::bff_base())).await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    resp.json::<OutsideRuns>()
        .await
        .map(|body| body.runs)
        .unwrap_or_default()
}

/// "Import into a project" for the saved run `run_id`: into `project_id`, or into the one project
/// whose repositories are the run's when `None`. `Ok` is the sentence to show; `Err` the reason
/// it was refused, in the server's words.
pub(super) async fn import_run(run_id: &str, project_id: Option<String>) -> Result<String, String> {
    let body = match project_id {
        Some(id) => serde_json::json!({ "project_id": id }),
        None => serde_json::json!({}),
    };
    let resp = reqwest::Client::new()
        .post(format!(
            "{}/api/inspections/{run_id}/import",
            crate::bff_base()
        ))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("could not reach the app's server: {e}"))?;
    let ok = resp.status().is_success();
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let message = body["message"].as_str().map(str::to_string);
    if ok {
        Ok(message.unwrap_or_else(|| format!("Run {run_id} was imported.")))
    } else {
        Err(message.unwrap_or_else(|| format!("Run {run_id} could not be imported.")))
    }
}

/// "Import into a project" on one row: the button, then the project, Import and Cancel, and a
/// refusal line.
///
/// On the Projects home's list (`project` `None`) the project is chosen from `projects`, or left
/// to the one whose repositories are the run's; the choice is reset whenever it opens or is
/// cancelled, and the list shows exactly the value Import sends. On a project's Inspection screen
/// (`project` the open project's id) the import goes into that project and there is no choice.
/// With `on_imported` the owner shows the result sentence (the Projects home's list, which the
/// run then leaves); without it the row shows it and offers the import no more.
#[component]
pub(super) fn RunImport(
    run_id: String,
    #[props(default)] projects: Vec<(String, String)>,
    #[props(default)] project: Option<String>,
    #[props(default)] on_imported: Option<EventHandler<String>>,
) -> Element {
    let mut choosing = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut chosen = use_signal(String::new);
    let mut refusal = use_signal(|| Option::<String>::None);
    let mut imported = use_signal(|| Option::<String>::None);
    let id = run_id.clone();
    let fixed = project.clone();
    let import = move |_| {
        let id = id.clone();
        let target = fixed
            .clone()
            .or_else(|| Some(chosen()).filter(|p| !p.is_empty()));
        busy.set(true);
        spawn(async move {
            match import_run(&id, target).await {
                Ok(line) => {
                    refusal.set(None);
                    choosing.set(false);
                    match on_imported {
                        Some(handler) => handler.call(line),
                        None => imported.set(Some(line)),
                    }
                }
                Err(why) => refusal.set(Some(why)),
            }
            busy.set(false);
        });
    };
    if let Some(line) = imported() {
        return rsx! {
            div { class: "outside-run-import",
                p { class: "onboard-gate-hint outside-run-import-result", "{line}" }
            }
        };
    }
    rsx! {
        div { class: "outside-run-import",
            if !choosing() {
                button {
                    class: "btn-edit-sm outside-run-import-button",
                    r#type: "button",
                    title: "Bring this run into a project for review. The project must hold exactly the run's repositories.",
                    onclick: move |_| {
                        refusal.set(None);
                        chosen.set(String::new());
                        choosing.set(true);
                    },
                    "Import into a project"
                }
            } else {
                if project.is_some() {
                    p { class: "onboard-gate-b outside-run-import-into", "{INTO_THIS_PROJECT}" }
                } else {
                    select {
                        class: "outside-run-import-project",
                        disabled: busy(),
                        value: "{chosen}",
                        onchange: move |e| chosen.set(e.value()),
                        option { value: "", selected: chosen().is_empty(), "{MATCHING_PROJECT}" }
                        for (pid, name) in projects.iter() {
                            option {
                                key: "{pid}",
                                value: "{pid}",
                                selected: chosen() == *pid,
                                "{name}"
                            }
                        }
                    }
                }
                button {
                    class: "btn-edit-sm outside-run-import-cancel",
                    r#type: "button",
                    disabled: busy(),
                    onclick: move |_| {
                        refusal.set(None);
                        chosen.set(String::new());
                        choosing.set(false);
                    },
                    "Cancel"
                }
                button {
                    class: "btn-run outside-run-import-confirm",
                    r#type: "button",
                    disabled: busy(),
                    onclick: import,
                    if busy() { "Importing\u{2026}" } else { "Import" }
                }
            }
            if let Some(why) = refusal() {
                p { class: "src-refusal outside-run-import-refusal", "{why}" }
            }
        }
    }
}

/// The list itself, for the runs `runs`. `on_changed` asks the owner to read the list again;
/// `imported` is the last import's sentence, shown above the list.
#[component]
pub(super) fn OutsideRunsList(
    runs: Vec<OutsideRun>,
    projects: Vec<(String, String)>,
    imported: Option<String>,
    on_changed: EventHandler<()>,
    on_imported: EventHandler<String>,
) -> Element {
    // Runs whose sessions this panel removed, with the server's sentence. A row still listed keeps
    // its own result line after the list is read again, though the run no longer offers the
    // delete. A run whose record cannot be read leaves the list once its list is gone (#997, the
    // product owner's ruling), so its sentence is shown above the list instead and outlives it.
    let mut removed = use_signal(std::collections::BTreeMap::<String, String>::new);
    let gone: Vec<String> = removed
        .read()
        .iter()
        .filter(|(id, _)| !runs.iter().any(|run| &run.id == *id))
        .map(|(_, line)| line.clone())
        .collect();
    if runs.is_empty() && imported.is_none() && gone.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "outside-runs",
            h2 { class: "outside-runs-title", "{HEADING}" }
            p { class: "lede outside-runs-lede", "{LEDE}" }
            if let Some(line) = imported {
                p { class: "onboard-gate-hint outside-run-import-result", "{line}" }
            }
            for line in gone {
                p { class: "onboard-gate-hint saved-run-delete-result outside-run-delete-result",
                    "{line}"
                }
            }
            ul { class: "saved-inspection-list outside-runs-list",
                for run in runs.iter() {
                    {
                        let id = run.id.clone();
                        let deletable = run.can_delete_source || removed.read().contains_key(&id);
                        rsx! {
                            li { key: "{run.id}", class: "outside-run-row",
                                span { class: "outside-run-line", "{run.line()}" }
                                if let Some(note) = &run.note {
                                    p { class: "outside-run-note", "{note}" }
                                }
                                p { class: "outside-run-sessions", "{run.session_files_line}" }
                                if deletable {
                                    RunDeleteSource {
                                        run_id: run.id.clone(),
                                        on_removed: move |line: String| {
                                            removed.write().insert(id.clone(), line);
                                            on_changed.call(());
                                        },
                                    }
                                }
                                if run.can_import {
                                    RunImport {
                                        run_id: run.id.clone(),
                                        projects: projects.clone(),
                                        on_imported: move |line| on_imported.call(line),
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

/// The panel on the Projects home: reads the list on open and after every delete or import.
/// `projects` are the app's projects (id, name), for the import's choice.
#[component]
pub(super) fn OutsideRunsPanel(projects: Vec<(String, String)>) -> Element {
    let mut refresh = use_signal(|| 0u32);
    // The last list read, kept while the next read is on its way so the rows (and the result
    // lines inside them) never blink out.
    let mut runs = use_signal(Vec::<OutsideRun>::new);
    let mut imported = use_signal(|| Option::<String>::None);
    let _reader = use_resource(move || {
        let _ = refresh();
        async move {
            runs.set(fetch_outside_runs().await);
        }
    });
    rsx! {
        OutsideRunsList {
            runs: runs(),
            projects,
            imported: imported(),
            on_changed: move |_| refresh += 1,
            on_imported: move |line| {
                imported.set(Some(line));
                refresh += 1;
            },
        }
    }
}

#[cfg(test)]
mod tests;
