//! The Projects home's table of saved command line runs that sit outside every project (#906,
//! #1135).
//!
//! A run of `camerata inspect` over folders no project holds, or a pass of `camerata
//! repeatability`, has no row under any project, so its Claude Code session files (their prompts
//! hold the client's source) could be removed only with `camerata run delete-source` for an id
//! the operator had to know. This panel lists those runs (`GET /api/inspections/outside`) in one
//! table on the console's table ([`CamerataTable`]): when each started, its repositories, its
//! status, its backend, its session files and the actions. The list can hold hundreds of runs, so
//! it follows the long-list rule: the default view is the complete runs, newest first, with a
//! count ("12 complete runs, 140 in all"); search and the status and backend filters narrow it
//! (the logic is `camerata_ui_core::outside_runs::view`); every column sorts; a page is 50 rows.
//!
//! Each row offers the run-level "Delete source" and, on a complete run, "Import into a project"
//! (`POST /api/inspections/:id/import`, the command line's import). Selected rows are deleted
//! together with the same confirmation as one row, with the count. After a delete the list is read
//! again; an imported run leaves the list and its result line stays above the table. The panel
//! renders nothing when there is no such run or the server cannot be reached.

use super::saved_inspections::delete_run_source;
use super::*;
use camerata_ui_core::outside_runs::view::{
    backend_options, bulk_delete_plan, bulk_result_line, count_line, delete_confirm_line, visible,
    OutsideQuery, PAGE_SIZE,
};
use camerata_ui_core::outside_runs::{
    OutsideRun, OutsideRuns, OutsideStatus, HEADING, INTO_THIS_PROJECT, LEDE, MATCHING_PROJECT,
};
use chorale_dioxus::UseTableHandle;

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

/// What the row's action cells share with the panel: the delete the confirmation is open for, the
/// projects an import can go into and what to do with an import's result line.
#[derive(Clone)]
struct OutsideCtx {
    /// The run ids a "Delete source" was pressed for, until it is confirmed or cancelled.
    pending: Signal<Option<Vec<String>>>,
    projects: Signal<Vec<(String, String)>>,
    on_imported: EventHandler<String>,
}

/// The actions cell of one row: "Delete source" where the run lists sessions, and "Import into a
/// project" on a complete run only. Reads the panel's [`OutsideCtx`]: a table cell is drawn by a
/// renderer that cannot hold the panel's signals itself.
#[component]
fn OutsideRowActions(run: OutsideRun) -> Element {
    let ctx = use_context::<OutsideCtx>();
    let mut pending = ctx.pending;
    let id = run.id.clone();
    let importable = run.can_import && run.status == OutsideStatus::Complete;
    rsx! {
        div { class: "outside-run-actions",
            if run.can_delete_source {
                button {
                    class: "btn-danger-outline saved-run-delete-button outside-run-delete",
                    r#type: "button",
                    title: "Remove the Claude Code session files this run left on this machine. Their prompts hold the client's source.",
                    onclick: move |_| pending.set(Some(vec![id.clone()])),
                    "Delete source"
                }
            }
            if importable {
                RunImport {
                    run_id: run.id.clone(),
                    projects: ctx.projects.read().clone(),
                    on_imported: Some(ctx.on_imported),
                }
            }
        }
    }
}

/// The table's columns. Every column but the actions sorts on the value it shows.
fn outside_columns() -> Vec<ColumnDef<OutsideRun>> {
    let status = BadgeVariantMap::new()
        .with(
            OutsideStatus::Complete.label(),
            BadgeVariant::new("complete", "green"),
        )
        .with(
            OutsideStatus::Incomplete.label(),
            BadgeVariant::new("did not finish", "orange"),
        )
        .with(
            OutsideStatus::Interrupted.label(),
            BadgeVariant::new("interrupted", "yellow"),
        )
        .with(
            OutsideStatus::Live.label(),
            BadgeVariant::new("running now", "blue"),
        )
        .with(
            OutsideStatus::Unreadable.label(),
            BadgeVariant::new("unreadable", "red"),
        );
    vec![
        ColumnDef::new(ColumnId("when"), "When", |r: &OutsideRun| {
            if r.started.is_empty() {
                CellValue::Empty
            } else {
                CellValue::Text(r.started.clone())
            }
        })
        .sortable()
        .initial_width(190.0),
        ColumnDef::new(
            ColumnId("repos"),
            "Folders or repositories",
            |r: &OutsideRun| CellValue::Text(r.repos_cell()),
        )
        .sortable()
        .initial_width(280.0),
        ColumnDef::new(ColumnId("status"), "Status", |r: &OutsideRun| {
            CellValue::Text(r.status.label().to_string())
        })
        .sortable()
        .render_kind(RenderKind::Badge(status))
        .initial_width(130.0),
        ColumnDef::new(ColumnId("backend"), "Backend", |r: &OutsideRun| {
            CellValue::Text(r.backend_label.clone())
        })
        .sortable()
        .initial_width(210.0),
        ColumnDef::new(ColumnId("sessions"), "Session files", |r: &OutsideRun| {
            r.session_files_count()
                .map_or(CellValue::Empty, |n| CellValue::Integer(n as i64))
        })
        .sortable()
        .initial_width(120.0),
        ColumnDef::new(ColumnId("actions"), "", |_: &OutsideRun| CellValue::Empty)
            .initial_width(330.0),
    ]
}

/// The table's rows for `shown`: one row each, in the order given.
fn outside_rows(shown: &[&OutsideRun]) -> Vec<(RowId, OutsideRun)> {
    shown.iter().map(|r| (RowId::new(), (*r).clone())).collect()
}

/// The table's state: its columns, the rows of `shown` and a page of [`PAGE_SIZE`].
fn outside_state(shown: &[&OutsideRun]) -> TableState<OutsideRun> {
    let mut state = TableState::new(outside_rows(shown), outside_columns());
    state.page_size = PAGE_SIZE;
    state
}

/// The ids of the runs selected in the table. Only rows the table holds now count, so a selection
/// the filter dropped is never deleted (the table drops it when the rows change).
fn selected_run_ids(handle: UseTableHandle<OutsideRun>) -> Vec<String> {
    let state = handle.signal();
    let state = state.read();
    state
        .rows
        .iter()
        .filter(|(id, _)| state.selection.contains(id))
        .map(|(_, run)| run.id.clone())
        .collect()
}

/// The table, for the runs `runs`. `on_changed` asks the owner to read the list again;
/// `imported` is the last import's sentence, shown above the table.
#[component]
pub(super) fn OutsideRunsList(
    runs: Vec<OutsideRun>,
    projects: Vec<(String, String)>,
    imported: Option<String>,
    on_changed: EventHandler<()>,
    on_imported: EventHandler<String>,
    /// The view the table opens on: the complete runs. A test opens another.
    #[props(default)]
    initial_query: OutsideQuery,
) -> Element {
    let mut query = use_signal(|| initial_query.clone());
    let mut pending = use_signal(|| Option::<Vec<String>>::None);
    let mut busy = use_signal(|| false);
    // What the last delete said (one sentence), and whether it was refused outright.
    let mut result = use_signal(|| Option::<(bool, String)>::None);
    let mut project_list = use_signal(|| projects.clone());
    use_effect(use_reactive!(|projects| project_list.set(projects)));
    use_context_provider(|| OutsideCtx {
        pending,
        projects: project_list,
        on_imported,
    });
    let handle = {
        let (first, opening) = (runs.clone(), initial_query.clone());
        use_table(move || outside_state(&visible(&first, &opening)))
    };
    // The table holds exactly the rows the query shows; it sorts and pages them. Changing the
    // rows drops the selection, so a hidden row is never deleted.
    use_effect(use_reactive!(|runs| {
        let shown = visible(&runs, &query.read());
        handle.set_rows(outside_rows(&shown));
    }));
    let backends = backend_options(&runs);
    let shown = visible(&runs, &query.read());
    let total = runs.len();
    if runs.is_empty() && imported.is_none() && result.read().is_none() {
        return rsx! {};
    }
    let selected = selected_run_ids(handle);
    let plan = bulk_delete_plan(&selected, &shown);
    let status_value = query
        .read()
        .status
        .map_or("all", OutsideStatus::label)
        .to_string();
    let backend_value = query.read().backend.clone().unwrap_or_default();
    let search_value = query.read().search.clone();
    let count = count_line(shown.len(), &query.read(), total);
    let confirm_ids = pending();
    let confirm = confirm_ids.as_ref().map(|ids| ids.len());
    let row_renderers = {
        let mut m = std::collections::HashMap::new();
        m.insert(
            ColumnId("actions"),
            std::sync::Arc::new(|run: &OutsideRun, _: &CellValue| {
                rsx! { OutsideRowActions { run: run.clone() } }
            }) as RowCellRenderer<OutsideRun>,
        );
        RowCellRenderers::new(m)
    };
    let ask_bulk = {
        let ids = plan.run_ids.clone();
        move |_| pending.set(Some(ids.clone()))
    };
    let confirm_delete = move |_| {
        let Some(ids) = pending() else { return };
        busy.set(true);
        spawn(async move {
            let mut removed = 0usize;
            let mut refused: Vec<(String, String)> = Vec::new();
            let mut said = String::new();
            for id in &ids {
                match delete_run_source(id).await {
                    Ok(line) => {
                        removed += 1;
                        said = line;
                    }
                    Err(why) => refused.push((id.clone(), why)),
                }
            }
            // One run: the server's own sentence, as the command line prints it. Several: the
            // count and each refusal.
            let line = if ids.len() == 1 {
                match refused.pop() {
                    Some((_, why)) => why,
                    None => said,
                }
            } else {
                bulk_result_line(removed, &refused)
            };
            result.set(Some((removed == 0, line)));
            pending.set(None);
            handle.deselect_all();
            busy.set(false);
            on_changed.call(());
        });
    };
    rsx! {
        div { class: "outside-runs",
            h2 { class: "outside-runs-title", "{HEADING}" }
            p { class: "lede outside-runs-lede", "{LEDE}" }
            if let Some(line) = imported {
                p { class: "onboard-gate-hint outside-run-import-result", "{line}" }
            }
            if let Some((refused, line)) = result() {
                if refused {
                    p { class: "src-refusal saved-run-delete-refusal", "{line}" }
                } else {
                    p { class: "onboard-gate-hint saved-run-delete-result", "{line}" }
                }
            }
            div { class: "findings-toolbar outside-runs-toolbar",
                input {
                    class: "outside-runs-search",
                    r#type: "search",
                    placeholder: "Search folders and repositories",
                    "aria-label": "Search folders and repositories",
                    value: "{search_value}",
                    oninput: move |e| query.write().search = e.value(),
                }
                select {
                    class: "outside-runs-status",
                    "aria-label": "Status",
                    value: "{status_value}",
                    onchange: move |e| {
                        let value = e.value();
                        query.write().status = OutsideStatus::ALL
                            .iter()
                            .copied()
                            .find(|s| s.label() == value);
                    },
                    for status in OutsideStatus::ALL {
                        option {
                            key: "{status.label()}",
                            value: "{status.label()}",
                            selected: status_value == status.label(),
                            "{status.label()}"
                        }
                    }
                    option { value: "all", selected: status_value == "all", "all statuses" }
                }
                select {
                    class: "outside-runs-backend",
                    "aria-label": "Backend",
                    value: "{backend_value}",
                    onchange: move |e| {
                        let value = e.value();
                        query.write().backend = Some(value).filter(|v| !v.is_empty());
                    },
                    option { value: "", selected: backend_value.is_empty(), "all backends" }
                    for backend in backends.iter() {
                        option {
                            key: "{backend}",
                            value: "{backend}",
                            selected: backend_value == *backend,
                            "{backend}"
                        }
                    }
                }
                if !plan.run_ids.is_empty() {
                    button {
                        class: "btn-danger-outline outside-runs-bulk-delete",
                        r#type: "button",
                        onclick: ask_bulk,
                        "Delete source ({plan.run_ids.len()})"
                    }
                }
            }
            p { class: "outside-runs-count", "{count}" }
            if let Some(n) = confirm {
                div { class: "outside-runs-confirm",
                    p { class: "onboard-gate-b saved-run-delete-confirm", "{delete_confirm_line(n)}" }
                    button {
                        class: "btn-edit-sm outside-runs-confirm-cancel",
                        r#type: "button",
                        disabled: busy(),
                        onclick: move |_| pending.set(None),
                        "Cancel"
                    }
                    button {
                        class: "btn-solid-danger saved-run-delete-confirm-button",
                        r#type: "button",
                        disabled: busy(),
                        onclick: confirm_delete,
                        if busy() { "Deleting\u{2026}" } else { "Delete source code" }
                    }
                }
            }
            if shown.is_empty() {
                p { class: "outside-runs-empty", "No run matches. Change the search or a filter." }
            }
            div { class: "outside-runs-table",
                CamerataTable {
                    handle,
                    sort_enabled: true,
                    selection_enabled: true,
                    row_cell_renderers: row_renderers,
                    row_class: RowClass::new(|_: &OutsideRun| Some("outside-run-row".to_string())),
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
    // lines above them) never blink out.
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
