//! The Projects home's table of saved runs that sit outside every project (#906, #1135, #1557).
//!
//! A run no project owns (it records no project and no project imported it) has no row under any
//! project: a run of `camerata inspect` over folders no project holds, a pass of `camerata
//! repeatability`, or an app run saved without a project (leftovers of test runs among them). Its
//! Claude Code session files (their prompts hold the client's source) could be removed only with
//! `camerata run delete-source` for an id the operator had to know. This panel lists those runs
//! (`GET /api/inspections/outside`) in one table on the console's table ([`CamerataTable`]): when
//! each started, its repositories, its status, where it was started, its backend, its session
//! files and the actions.
//!
//! The list can hold thousands of runs (the owner's machine held about 12,000), so the server
//! filters, counts and pages it (#1557) and the app holds one page of 50 at a time: the default
//! view is the complete runs, newest first, with a count ("12 complete runs, 140 in all"); search
//! and the status and backend filters narrow it (`camerata_ui_core::outside_runs::view` builds the
//! query); Previous and Next step through the pages.
//!
//! Each row offers the run-level "Delete source" and, on a complete command line run, "Import into
//! a project" (`POST /api/inspections/:id/import`, the command line's import). Selected rows can be
//! deleted together ("Delete source" for their session files, "Delete runs" for the whole saved
//! runs), and "Delete all matching" deletes every run the view matches on every page; each asks
//! first, with the count and how many of the runs may belong to a project in another data folder
//! (they record a project that does not own them here), and nothing is deleted automatically. After a delete the page is read
//! again; an imported run leaves the list and its result line stays above the table. The panel
//! renders nothing when there is no such run or the server cannot be reached.

use super::saved_inspections::delete_run_source;
use super::*;
use camerata_ui_core::outside_runs::view::{
    bulk_delete_plan, bulk_result_line, count_line, delete_all_confirm_line, delete_confirm_line,
    delete_runs_confirm_line, delete_runs_plan, deleted_runs_line, next_offset,
    other_project_count, page_line, previous_offset, query_pairs, thousands, OutsideQuery,
    PAGE_SIZE,
};
use camerata_ui_core::outside_runs::{
    OutsideRun, OutsideRuns, OutsideStatus, SessionFiles, HEADING, INTO_THIS_PROJECT, LEDE,
    MATCHING_PROJECT, OTHER_PROJECT_WARNING,
};
use chorale_dioxus::UseTableHandle;

/// One page of the runs outside every project that `query` matches, from `offset`, newest first,
/// with the counts. `None` when the server cannot be reached or answers anything else: the panel
/// then keeps what it showed rather than a false alarm.
pub(super) async fn fetch_outside_runs(query: &OutsideQuery, offset: usize) -> Option<OutsideRuns> {
    let resp = reqwest::Client::new()
        .get(format!("{}/api/inspections/outside", crate::bff_base()))
        .query(&query_pairs(query, offset))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<OutsideRuns>().await.ok()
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

/// The tooltip of "Import into a project".
const IMPORT_TITLE: &str = "Bring this run into a project for review. The project must hold \
    exactly the run's repositories.";

/// "Import into a project" on one row: the button, then the project, Import and Cancel, and a
/// refusal line.
///
/// In the Projects home's block above its table (`project` `None`, `on_closed` set, so the button
/// is the row's and the choice is open at once) the project is chosen from `projects`, or left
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
    /// The table's import block: the choice is open from the start, and Cancel calls this.
    #[props(default)]
    on_closed: Option<EventHandler<()>>,
    /// Whether an import is on its way, for an owner that must not take the control down then.
    #[props(default)]
    on_its_way: Option<Signal<bool>>,
) -> Element {
    let mut choosing = use_signal(|| on_closed.is_some());
    let own_busy = use_signal(|| false);
    let mut busy = on_its_way.unwrap_or(own_busy);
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
                    busy.set(false);
                    match on_imported {
                        Some(handler) => handler.call(line),
                        None => imported.set(Some(line)),
                    }
                }
                Err(why) => {
                    refusal.set(Some(why));
                    busy.set(false);
                }
            }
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
                    title: "{IMPORT_TITLE}",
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
                        match on_closed {
                            Some(handler) => handler.call(()),
                            None => choosing.set(false),
                        }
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

/// What is waiting for the owner's confirmation: a "Delete source" of some runs, a "Delete runs"
/// of some runs, or "Delete all matching" with the count he was shown.
#[derive(Debug, Clone, PartialEq)]
enum PendingDelete {
    Source(Vec<String>),
    /// `other_project` of the runs were started in a project that does not own them here.
    Runs {
        ids: Vec<String>,
        other_project: usize,
    },
    AllMatching {
        query: OutsideQuery,
        expected: usize,
        other_project: usize,
    },
}

/// What the row's action cells share with the panel: the delete the confirmation is open for and
/// the run the import block is open for. Both open above the table: a cell has a fixed width and
/// cuts off what does not fit, so a button in it could be out of the mouse's reach.
#[derive(Clone, Copy)]
struct OutsideCtx {
    /// The delete a button asked for, until it is confirmed or cancelled.
    pending: Signal<Option<PendingDelete>>,
    /// The run "Import into a project" was pressed on, until it is imported or cancelled.
    importing: Signal<Option<OutsideRun>>,
    /// A delete or an import is on its way: the block it was started from stays until it answers.
    deleting: Signal<bool>,
    import_out: Signal<bool>,
}

impl OutsideCtx {
    fn out(&self) -> bool {
        (self.deleting)() || (self.import_out)()
    }

    /// Open the confirmation of `delete`, in place of what is open above the table.
    fn ask_delete(mut self, delete: PendingDelete) {
        if !self.out() {
            self.importing.set(None);
            self.pending.set(Some(delete));
        }
    }

    /// Open the import of `run`, in place of what is open above the table.
    fn ask_import(mut self, run: OutsideRun) {
        if !self.out() {
            self.pending.set(None);
            self.importing.set(Some(run));
        }
    }

    /// Close what is open above the table.
    fn close(mut self) {
        if !self.out() {
            self.pending.set(None);
            self.importing.set(None);
        }
    }
}

/// Bring a block that has just opened above the table into view: the row it was asked from can be
/// far below it.
fn show_block(e: &Event<MountedData>) {
    let block = e.data();
    spawn(async move {
        let _ = block.scroll_to(ScrollBehavior::Instant).await;
    });
}

/// The run a block above the table is about, in words.
fn run_line(run: &OutsideRun) -> String {
    if run.started.is_empty() {
        return format!("Run {}", run.id);
    }
    format!("{}, started {}", run.repos_cell(), run.started)
}

/// The actions cell of one row: "Delete source" where the run lists sessions, and "Import into a
/// project" on a complete command line run only. Reads the panel's [`OutsideCtx`]: a table cell
/// is drawn by a renderer that cannot hold the panel's signals itself.
#[component]
fn OutsideRowActions(run: OutsideRun) -> Element {
    let ctx = use_context::<OutsideCtx>();
    let id = run.id.clone();
    let importable = run.can_import && run.status == OutsideStatus::Complete;
    rsx! {
        div { class: "outside-run-actions",
            if run.can_delete_source {
                button {
                    class: "btn-danger-outline saved-run-delete-button outside-run-delete",
                    r#type: "button",
                    title: "Remove the Claude Code session files this run left on this machine. Their prompts hold the client's source.",
                    disabled: ctx.out(),
                    onclick: move |_| ctx.ask_delete(PendingDelete::Source(vec![id.clone()])),
                    "Delete source"
                }
            }
            if importable {
                button {
                    class: "btn-edit-sm outside-run-import-button",
                    r#type: "button",
                    title: "{IMPORT_TITLE}",
                    disabled: ctx.out(),
                    onclick: move |_| ctx.ask_import(run.clone()),
                    "Import into a project"
                }
            }
        }
    }
}

/// The table's columns. The server orders the rows (newest first) and pages them, so a column does
/// not sort: a sort of one page would claim an order the other pages do not follow.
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
        .initial_width(190.0),
        ColumnDef::new(
            ColumnId("repos"),
            "Folders or repositories",
            |r: &OutsideRun| CellValue::Text(r.repos_cell()),
        )
        .initial_width(280.0),
        ColumnDef::new(ColumnId("status"), "Status", |r: &OutsideRun| {
            CellValue::Text(r.status.label().to_string())
        })
        .render_kind(RenderKind::Badge(status))
        .initial_width(130.0),
        ColumnDef::new(ColumnId("project"), "Project", |r: &OutsideRun| {
            match r.project_cell() {
                "" => CellValue::Empty,
                cell => CellValue::Text(cell.to_string()),
            }
        })
        .initial_width(220.0),
        ColumnDef::new(ColumnId("origin"), "Started from", |r: &OutsideRun| {
            CellValue::Text(r.origin_label().to_string())
        })
        .initial_width(130.0),
        ColumnDef::new(ColumnId("backend"), "Backend", |r: &OutsideRun| {
            CellValue::Text(r.backend_label.clone())
        })
        .initial_width(210.0),
        ColumnDef::new(
            ColumnId("sessions"),
            "Session files",
            |r: &OutsideRun| match (&r.session_files, r.session_files_count()) {
                (_, Some(n)) => CellValue::Integer(n as i64),
                (SessionFiles::Unreadable { .. }, None) => {
                    CellValue::Text("cannot be read".to_string())
                }
                _ => CellValue::Empty,
            },
        )
        .initial_width(120.0),
        ColumnDef::new(ColumnId("actions"), "", |_: &OutsideRun| CellValue::Empty)
            .initial_width(330.0),
    ]
}

/// The table's rows for the page `runs`: one row each, in the server's order.
fn outside_rows(runs: &[OutsideRun]) -> Vec<(RowId, OutsideRun)> {
    runs.iter().map(|r| (RowId::new(), r.clone())).collect()
}

/// The table's state: its columns and the rows of one page. The page is never longer than
/// [`PAGE_SIZE`], so the table shows it whole.
fn outside_state(runs: &[OutsideRun]) -> TableState<OutsideRun> {
    let mut state = TableState::new(outside_rows(runs), outside_columns());
    state.page_size = PAGE_SIZE;
    state
}

/// The ids of the runs selected in the table. Only rows the table holds now count, so a selection
/// of a page no longer shown is never deleted (the table drops it when the rows change).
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

/// `POST /api/inspections/outside/delete` with `body`: the count of runs deleted and the refusals
/// (run id, reason), or the plain reason nothing was deleted.
async fn delete_runs_request(
    body: serde_json::Value,
) -> Result<(usize, Vec<(String, String)>), String> {
    let resp = reqwest::Client::new()
        .post(format!(
            "{}/api/inspections/outside/delete",
            crate::bff_base()
        ))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("could not reach the app's server: {e}"))?;
    let ok = resp.status().is_success();
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    if !ok {
        return Err(body["message"]
            .as_str()
            .unwrap_or("The runs could not be deleted.")
            .to_string());
    }
    let deleted = body["deleted"].as_u64().unwrap_or(0) as usize;
    let refused = body["refused"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    (
                        r["run_id"].as_str().unwrap_or_default().to_string(),
                        r["message"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((deleted, refused))
}

/// Carry out `delete` (already confirmed): the session files of some runs, some whole runs, or
/// every run the query matches. Returns whether nothing was removed, and the line to show.
async fn carry_out(delete: PendingDelete) -> (bool, String) {
    match delete {
        PendingDelete::Source(ids) => {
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
            (removed == 0, line)
        }
        PendingDelete::Runs { ids, .. } => {
            match delete_runs_request(serde_json::json!({ "run_ids": ids })).await {
                Ok((deleted, refused)) => (deleted == 0, deleted_runs_line(deleted, &refused)),
                Err(why) => (true, why),
            }
        }
        PendingDelete::AllMatching {
            query, expected, ..
        } => {
            let body = serde_json::json!({
                "matching": query.filter_json(),
                "expected": expected,
            });
            match delete_runs_request(body).await {
                Ok((deleted, refused)) => (deleted == 0, deleted_runs_line(deleted, &refused)),
                Err(why) => (true, why),
            }
        }
    }
}

/// The confirmation's words and its button, for `delete`.
fn confirmation(delete: &PendingDelete) -> (String, &'static str) {
    match delete {
        PendingDelete::Source(ids) => (delete_confirm_line(ids.len()), "Delete source code"),
        PendingDelete::Runs { ids, other_project } => (
            delete_runs_confirm_line(ids.len(), *other_project),
            "Delete runs",
        ),
        PendingDelete::AllMatching {
            query,
            expected,
            other_project,
        } => (
            delete_all_confirm_line(*expected, *other_project, query),
            "Delete all matching",
        ),
    }
}

/// The run `delete` is about, when it is about one the page shows.
fn one_run<'a>(delete: &PendingDelete, shown: &'a [OutsideRun]) -> Option<&'a OutsideRun> {
    let (PendingDelete::Source(ids) | PendingDelete::Runs { ids, .. }) = delete else {
        return None;
    };
    let [id] = ids.as_slice() else { return None };
    shown.iter().find(|run| run.id == *id)
}

/// The table, for one page of the runs outside every project. `query` and `offset` are what the
/// page was read for; `on_query` asks the owner to read another (a changed filter starts again at
/// the first page); `on_changed` asks it to read the same page again; `imported` is the last
/// import's sentence, shown above the table.
#[component]
pub(super) fn OutsideRunsList(
    page: OutsideRuns,
    query: OutsideQuery,
    offset: usize,
    projects: Vec<(String, String)>,
    imported: Option<String>,
    on_query: EventHandler<(OutsideQuery, usize)>,
    on_changed: EventHandler<()>,
    on_imported: EventHandler<String>,
) -> Element {
    let mut pending = use_signal(|| Option::<PendingDelete>::None);
    let mut importing = use_signal(|| Option::<OutsideRun>::None);
    let import_out = use_signal(|| false);
    let mut busy = use_signal(|| false);
    // What the last delete said (one sentence), and whether it was refused outright.
    let mut result = use_signal(|| Option::<(bool, String)>::None);
    let ctx = use_context_provider(|| OutsideCtx {
        pending,
        importing,
        deleting: busy,
        import_out,
    });
    let handle = {
        let first = page.runs.clone();
        use_table(move || outside_state(&first))
    };
    // The table holds exactly the page's rows. Changing the rows drops the selection, so a row of
    // another page is never deleted.
    let rows = page.runs.clone();
    use_effect(use_reactive!(|rows| {
        handle.set_rows(outside_rows(&rows));
    }));
    if page.total == 0 && imported.is_none() && result.read().is_none() {
        return rsx! {};
    }
    let shown = page.runs.clone();
    let selected = selected_run_ids(handle);
    let plan = bulk_delete_plan(&selected, &shown);
    let runs_plan = delete_runs_plan(&selected, &shown);
    let status_value = query.status.map_or("all", OutsideStatus::label).to_string();
    let backend_value = query.backend.clone().unwrap_or_default();
    let search_value = query.search.clone();
    let count = count_line(page.matched, &query, page.total);
    let pages = page_line(offset, shown.len(), page.matched);
    let previous = previous_offset(offset);
    let next = next_offset(offset, shown.len(), page.matched);
    let confirm = pending().map(|p| {
        let (line, button) = confirmation(&p);
        (line, button, one_run(&p, &shown).map(run_line))
    });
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
    let ask_source = {
        let ids = plan.run_ids.clone();
        move |_| ctx.ask_delete(PendingDelete::Source(ids.clone()))
    };
    let ask_runs = {
        let ids = runs_plan.clone();
        let other_project = other_project_count(&ids, &shown);
        move |_| {
            ctx.ask_delete(PendingDelete::Runs {
                ids: ids.clone(),
                other_project,
            })
        }
    };
    let ask_all = {
        let query = query.clone();
        let expected = page.matched;
        let other_project = page.matched_other_project;
        move |_| {
            ctx.ask_delete(PendingDelete::AllMatching {
                query: query.clone(),
                expected,
                other_project,
            })
        }
    };
    let confirm_delete = move |_| {
        let Some(delete) = pending() else { return };
        busy.set(true);
        spawn(async move {
            let said = carry_out(delete).await;
            result.set(Some(said));
            pending.set(None);
            handle.deselect_all();
            busy.set(false);
            on_changed.call(());
        });
    };
    // Another search, filter or page: a block left open would be about rows no longer shown.
    let on_query = EventHandler::new(move |asked: (OutsideQuery, usize)| {
        ctx.close();
        on_query.call(asked);
    });
    let search_query = query.clone();
    let status_query = query.clone();
    let backend_query = query.clone();
    let page_query = query.clone();
    let next_query = query.clone();
    rsx! {
        div { class: "outside-runs",
            h2 { class: "outside-runs-title", "{HEADING}" }
            p { class: "lede outside-runs-lede", "{LEDE}" }
            if page.matched_other_project > 0 {
                p { class: "onboard-gate-hint outside-runs-other-project", "{OTHER_PROJECT_WARNING}" }
            }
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
                    oninput: move |e| {
                        let mut q = search_query.clone();
                        q.search = e.value();
                        on_query.call((q, 0));
                    },
                }
                select {
                    class: "outside-runs-status",
                    "aria-label": "Status",
                    value: "{status_value}",
                    onchange: move |e| {
                        let value = e.value();
                        let mut q = status_query.clone();
                        q.status = OutsideStatus::ALL
                            .iter()
                            .copied()
                            .find(|s| s.label() == value);
                        on_query.call((q, 0));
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
                        let mut q = backend_query.clone();
                        q.backend = Some(value).filter(|v| !v.is_empty());
                        on_query.call((q, 0));
                    },
                    option { value: "", selected: backend_value.is_empty(), "all backends" }
                    for backend in page.backends.iter() {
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
                        onclick: ask_source,
                        "Delete source ({plan.run_ids.len()})"
                    }
                }
                if !runs_plan.is_empty() {
                    button {
                        class: "btn-danger-outline outside-runs-delete-runs",
                        r#type: "button",
                        title: "Delete the selected runs from this machine: their saved folders and the Claude Code session files they list.",
                        onclick: ask_runs,
                        "Delete runs ({runs_plan.len()})"
                    }
                }
                if page.matched > 0 {
                    button {
                        class: "btn-danger-outline outside-runs-delete-all",
                        r#type: "button",
                        title: "Delete every run this view matches, on every page, after a confirmation that names the count.",
                        onclick: ask_all,
                        "Delete all {thousands(page.matched)} matching"
                    }
                }
            }
            p { class: "outside-runs-count", "{count}" }
            if let Some(run) = importing() {
                div {
                    key: "{run.id}",
                    class: "outside-runs-import",
                    onmounted: move |e| show_block(&e),
                    p { class: "outside-runs-block-run", "Import into a project: {run_line(&run)}" }
                    RunImport {
                        run_id: run.id.clone(),
                        projects: projects.clone(),
                        on_imported: move |line| {
                            importing.set(None);
                            on_imported.call(line);
                        },
                        on_closed: move |()| importing.set(None),
                        on_its_way: import_out,
                    }
                }
            }
            if let Some((line, button_label, about)) = confirm {
                div {
                    class: "outside-runs-confirm",
                    onmounted: move |e| show_block(&e),
                    if let Some(about) = about {
                        p { class: "outside-runs-block-run", "{about}" }
                    }
                    p { class: "onboard-gate-b saved-run-delete-confirm", "{line}" }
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
                        if busy() { "Deleting\u{2026}" } else { "{button_label}" }
                    }
                }
            }
            if shown.is_empty() {
                p { class: "outside-runs-empty", "No run matches. Change the search or a filter." }
            }
            div { class: "outside-runs-table",
                CamerataTable {
                    handle,
                    sort_enabled: false,
                    selection_enabled: true,
                    row_cell_renderers: row_renderers,
                    row_class: RowClass::new(|_: &OutsideRun| Some("outside-run-row".to_string())),
                }
            }
            if !pages.is_empty() {
                div { class: "outside-runs-pager",
                    button {
                        class: "btn-edit-sm outside-runs-previous",
                        r#type: "button",
                        disabled: previous.is_none(),
                        onclick: move |_| {
                            if let Some(at) = previous {
                                on_query.call((page_query.clone(), at));
                            }
                        },
                        "Previous"
                    }
                    span { class: "outside-runs-page", "{pages}" }
                    button {
                        class: "btn-edit-sm outside-runs-next",
                        r#type: "button",
                        disabled: next.is_none(),
                        onclick: move |_| {
                            if let Some(at) = next {
                                on_query.call((next_query.clone(), at));
                            }
                        },
                        "Next"
                    }
                }
            }
        }
    }
}

/// The panel on the Projects home: reads one page of the list on open, on every change of the
/// filter or the page, and after every delete or import. `projects` are the app's projects (id,
/// name), for the import's choice.
#[component]
pub(super) fn OutsideRunsPanel(projects: Vec<(String, String)>) -> Element {
    let mut refresh = use_signal(|| 0u32);
    let mut query = use_signal(OutsideQuery::default);
    let mut offset = use_signal(|| 0usize);
    // The last page read, kept while the next read is on its way so the rows (and the result
    // lines above them) never blink out.
    let mut page = use_signal(OutsideRuns::default);
    let mut imported = use_signal(|| Option::<String>::None);
    let _reader = use_resource(move || {
        let _ = refresh();
        let asked = query();
        let at = offset();
        async move {
            if let Some(read) = fetch_outside_runs(&asked, at).await {
                // A slower answer to an older query never replaces a newer one.
                if *query.peek() == asked && *offset.peek() == at {
                    // A delete can empty the last page: step back to the page that now is last.
                    if read.runs.is_empty() && at > 0 && read.matched > 0 {
                        offset.set((read.matched - 1) / PAGE_SIZE * PAGE_SIZE);
                    }
                    page.set(read);
                }
            }
        }
    });
    rsx! {
        OutsideRunsList {
            page: page(),
            query: query(),
            offset: offset(),
            projects,
            imported: imported(),
            on_query: move |(q, at): (OutsideQuery, usize)| {
                query.set(q);
                offset.set(at);
            },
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
