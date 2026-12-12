//! The AI lane of the review screen (#759): the read-only view of the AI section the package is
//! built from, read through the one endpoint that returns it (`GET .../review/ai`).
//!
//! The lane has no table of its own: each view mounts the shared [`CamerataTable`] (the Flat
//! view's component) with its own rows and columns, and the view buttons swap them. Only the
//! **Findings** and **Call sites** views are built; the others are disabled buttons that say so.
//! The detail pane is a focusable region beside the table: while it holds focus `J` and `K` move
//! the row cursor, Enter opens the row's detail and Esc closes it, as in the Flat view. The lane
//! decides nothing and counts nothing: the findings it lists are decided in the other lanes, and
//! **Open** on one switches to the Tree with that site selected (the shell's door).

use std::collections::BTreeMap;

use camerata_api_types::ai_inventory::{AiCallSite, AiFindingAtCall, AiLaneView};
use camerata_ui_core::ai_lane::{
    call_site_row, copy_text, detail_lines, finding_line, finding_row, step_cursor, summary_line,
    AiFindingRow, AiView, CallSiteRow, COPIED, INCOMPLETE, LOADING, NOT_BUILT, NO_AI_FINDING,
    NO_CALL, NO_FINDING_AT_CALL, NO_FINDING_MATCH, NO_MATCH,
};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::shell::lane_for_key;
use camerata_ui_core::tree::ViewStatus;
use chorale_core::views::filtered_sorted_pairs;

use super::scan::PlaceOpen;
use super::tree::{DoorRequest, ShellRefresh};
use super::*;
use camerata_ui::review_io::ReviewApi;

/// The `data-control` marks of the lane's controls, for the tests that click them.
pub(crate) mod mark {
    pub const RETRY: &str = "ai-retry";
    pub const OPEN_IN_VIEWER: &str = "ai-open-in-viewer";
    pub const COPY_ENTRY: &str = "ai-copy-entry";
    pub const OPEN_FINDING: &str = "ai-open-finding";
    pub const CLEAR_FILTERS: &str = "ai-clear-filters";
    pub const CLOSE_DETAIL: &str = "ai-close-detail";

    /// The button of a view.
    pub fn view(slug: &str) -> String {
        format!("ai-view-{slug}")
    }

    /// The place cell of a call site's row: a click on it opens the row like a row click.
    pub fn row(entry_id: &str) -> String {
        format!("ai-row-{entry_id}")
    }
}

/// The detail pane's element id: row clicks move focus there, so the keys work at once.
pub(crate) const DETAIL_ID: &str = "ai-detail";

/// A filter the Call sites table starts with, for the tests of the state where a filter hides
/// every row (the harness cannot type into the table's filter row). It goes through the same
/// `set_filter` the filter row calls.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct StartFilter(pub &'static str, pub String);

/// The lane with its I/O: reads the section once, again after every write any lane makes (a
/// decision changes a finding's decision word), and again on **Retry**.
#[component]
pub(crate) fn AiLaneHost(
    /// The commit each repo was inspected at, for the code viewer.
    #[props(default)]
    audited_shas: ReadSignal<BTreeMap<String, String>>,
) -> Element {
    let api = use_context::<ReviewApi>();
    let refresh = try_use_context::<ShellRefresh>();
    let project = try_use_context::<camerata_ui::review_io::ReviewProject>()
        .map(|p| p.0)
        .unwrap_or_default();
    let mut status = use_signal(|| ViewStatus::<AiLaneView>::Loading);
    let load = use_callback(move |show_loading: bool| {
        let api = api.clone();
        if show_loading {
            status.set(ViewStatus::Loading);
        }
        spawn(async move {
            match api.reads.ai_inventory().await {
                Ok(v) => status.set(ViewStatus::Ready(v)),
                Err(e) => status.set(ViewStatus::Failed(e.message)),
            }
        });
    });
    use_effect(move || {
        if let Some(r) = refresh {
            let _ = r.0.read();
        }
        load.call(false);
    });
    rsx! {
        AiLane {
            status: status.read().clone(),
            on_retry: move |()| load.call(true),
            audited_shas: audited_shas(),
            project_id: project,
        }
    }
}

/// The lane: the states, the view buttons, the incomplete banner and the view that is showing.
#[component]
pub(crate) fn AiLane(
    status: ViewStatus<AiLaneView>,
    #[props(default)] on_retry: Callback<()>,
    #[props(default)] audited_shas: BTreeMap<String, String>,
    #[props(default)] project_id: String,
) -> Element {
    let mut view = use_signal(|| AiView::DEFAULT);
    let data = match status {
        ViewStatus::Loading => {
            return rsx! {
                div { class: "ai-lane", p { class: "review-loading", "{LOADING}" } }
            }
        }
        ViewStatus::Failed(message) => {
            return rsx! {
                div { class: "ai-lane",
                    div { class: "review-banner", role: "alert",
                        span { class: "review-banner-msg", "{message}" }
                        button {
                            class: "btn-edit-sm",
                            "data-control": mark::RETRY,
                            onclick: move |_| on_retry.call(()),
                            "Retry"
                        }
                    }
                }
            }
        }
        ViewStatus::Ready(data) => data,
    };
    let active = view();
    let incomplete = data.section.incomplete.clone();
    rsx! {
        div { class: "ai-lane",
            div { class: "ai-views", role: "group", "aria-label": "AI views",
                for v in AiView::ALL {
                    button {
                        key: "{v.slug()}",
                        id: "ai-view-{v.slug()}",
                        class: if v == active { "triage-tab active" } else { "triage-tab" },
                        "data-control": mark::view(v.slug()),
                        "aria-pressed": "{v == active}",
                        disabled: !v.is_built(),
                        title: if v.is_built() { v.label().to_string() } else { format!("{}: {NOT_BUILT}", v.label()) },
                        onclick: move |_| view.set(v),
                        "{v.label()}"
                    }
                }
            }
            if !incomplete.is_empty() {
                div { class: "review-banner ai-incomplete", role: "status",
                    p { class: "review-banner-msg", "{INCOMPLETE}" }
                    ul {
                        for sentence in incomplete {
                            li { "{sentence}" }
                        }
                    }
                }
            }
            {
                match active {
                    AiView::CallSites => rsx! {
                        CallSitesView {
                            key: "{data.run_id}-call-sites",
                            calls: data.section.call_sites.clone(),
                            summary: summary_line(&data.section),
                            audited_shas: audited_shas.clone(),
                            project_id: project_id.clone(),
                        }
                    },
                    AiView::Findings => rsx! {
                        FindingsView {
                            key: "{data.run_id}-findings",
                            rows: data.findings.iter().map(finding_row).collect::<Vec<_>>(),
                            doors: data
                                .findings
                                .iter()
                                .map(|f| (f.finding.key.clone(), door_of(&f.finding)))
                                .collect::<Vec<_>>(),
                        }
                    },
                    _ => rsx! { p { class: "pane-empty", "{NOT_BUILT}" } },
                }
            }
        }
    }
}

/// The tree's door to a finding: its site, in the sub-group it sits in.
fn door_of(f: &AiFindingAtCall) -> Door {
    Door::Site {
        key: f.key.clone(),
        rule_id: f.rule_id.clone(),
        node_id: f.node_id.clone(),
    }
}

fn call_columns() -> Vec<ColumnDef<CallSiteRow>> {
    vec![
        ColumnDef::new(ColumnId("provider"), "Provider", |r: &CallSiteRow| {
            CellValue::Text(r.provider.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(110.0),
        ColumnDef::new(ColumnId("model"), "Model", |r: &CallSiteRow| {
            CellValue::Text(r.model.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(170.0),
        ColumnDef::new(ColumnId("file_line"), "File:line", |r: &CallSiteRow| {
            CellValue::Text(r.file_line.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(240.0),
        ColumnDef::new(ColumnId("function"), "Function", |r: &CallSiteRow| {
            CellValue::Text(r.function.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(150.0),
        ColumnDef::new(ColumnId("prompt"), "Prompt", |r: &CallSiteRow| {
            CellValue::Text(r.prompt.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(170.0),
        ColumnDef::new(ColumnId("tools"), "Tools", |r: &CallSiteRow| {
            CellValue::Text(r.tools.clone())
        })
        .sortable()
        .initial_width(90.0),
        ColumnDef::new(ColumnId("stores"), "Stores", |r: &CallSiteRow| {
            CellValue::Text(r.stores.clone())
        })
        .sortable()
        .initial_width(90.0),
        ColumnDef::new(ColumnId("findings"), "Findings", |r: &CallSiteRow| {
            CellValue::Integer(i64::try_from(r.findings).unwrap_or(i64::MAX))
        })
        .sortable()
        .initial_width(90.0),
    ]
}

/// The Call sites view: the summary line, the shared table and the detail pane beside it.
/// How a call's File:line cell opens the call: the cell renderer is shared across threads, so it
/// takes the lane's open action from this context when it draws.
#[derive(Clone, Copy)]
struct OpenCall(Callback<String>);

#[component]
fn CallSitesView(
    calls: Vec<AiCallSite>,
    summary: String,
    audited_shas: BTreeMap<String, String>,
    project_id: String,
) -> Element {
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    let door = try_use_context::<DoorRequest>();
    let lanes = try_use_context::<super::review_shell::LaneControl>();
    // Row ids minted once per mount, in the package's order (file, then position).
    let rows: Vec<(RowId, CallSiteRow)> = use_hook({
        let calls = calls.clone();
        move || {
            calls
                .iter()
                .map(|c| (RowId::new(), call_site_row(c)))
                .collect()
        }
    });
    let handle = use_table({
        let rows = rows.clone();
        move || TableState::new(rows.clone(), call_columns())
    });
    let mut cursor = use_signal(|| Option::<String>::None);
    let mut open = use_signal(|| Option::<String>::None);
    let mut place = use_signal(|| Option::<PlaceOpen>::None);
    #[cfg(test)]
    {
        let start = try_use_context::<StartFilter>();
        use_effect(move || {
            if let Some(StartFilter(column, text)) = start.clone() {
                handle.set_filter(ColumnId(column), Some(FilterValue::Text(text)));
            }
        });
    }

    if calls.is_empty() {
        return rsx! { p { class: "pane-empty ai-no-call", "{NO_CALL}" } };
    }

    let visible: Vec<String> = filtered_sorted_pairs(&handle.signal().read())
        .into_iter()
        .map(|(_, r)| r.entry_id)
        .collect();
    let hidden_all = visible.is_empty();
    let at = cursor();
    let row_class = RowClass::new(move |r: &CallSiteRow| {
        (Some(&r.entry_id) == at.as_ref()).then(|| "row-cursor".to_string())
    });
    let id_by_row: std::collections::HashMap<RowId, String> = rows
        .iter()
        .map(|(id, r)| (*id, r.entry_id.clone()))
        .collect();
    let select = use_callback(move |entry: String| {
        cursor.set(Some(entry.clone()));
        open.set(Some(entry));
        super::viewer::focus_element(DETAIL_ID);
    });
    use_context_provider(|| OpenCall(select));
    let renderers = {
        let mut m: std::collections::HashMap<ColumnId, RowCellRenderer<CallSiteRow>> =
            std::collections::HashMap::new();
        m.insert(
            ColumnId("model"),
            std::sync::Arc::new(|r: &CallSiteRow, _v: &CellValue| {
                rsx! { span { class: "ai-model", title: "{r.model_tip}", "{r.model}" } }
            }) as RowCellRenderer<CallSiteRow>,
        );
        m.insert(
            ColumnId("file_line"),
            // The renderer must be Send + Sync, so it captures nothing: the click reaches the
            // lane through the [`OpenCall`] context the view provides.
            std::sync::Arc::new(|r: &CallSiteRow, _v: &CellValue| {
                let entry = r.entry_id.clone();
                let open_call = try_consume_context::<OpenCall>();
                rsx! {
                    span {
                        class: "ai-place",
                        "data-control": mark::row(&r.entry_id),
                        // The row's own click opens the call too; this one stops there, so a click
                        // on the place opens it once.
                        onclick: move |e: MouseEvent| {
                            e.stop_propagation();
                            if let Some(OpenCall(select)) = open_call {
                                select.call(entry.clone());
                            }
                        },
                        "{r.file_line}"
                    }
                }
            }) as RowCellRenderer<CallSiteRow>,
        );
        RowCellRenderers::new(m)
    };
    let detail = open().and_then(|id| calls.iter().find(|c| c.entry_id == id).cloned());
    let has_detail = detail.is_some();
    let on_key = move |e: KeyboardEvent| {
        let m = e.modifiers();
        let claimed = m.contains(Modifiers::CONTROL)
            || m.contains(Modifiers::ALT)
            || m.contains(Modifiers::META);
        let key = e.key().to_string();
        if let Some(next) = lane_for_key(&key, claimed, false) {
            if let Some(mut lanes) = lanes {
                lanes.0.set(next);
                e.prevent_default();
            }
            return;
        }
        if claimed {
            return;
        }
        let ids: Vec<String> = filtered_sorted_pairs(&handle.signal().peek())
            .into_iter()
            .map(|(_, r)| r.entry_id)
            .collect();
        let at = cursor
            .peek()
            .as_ref()
            .and_then(|c| ids.iter().position(|i| i == c));
        match key.as_str() {
            "j" | "J" => {
                cursor.set(step_cursor(at, 1, ids.len()).map(|i| ids[i].clone()));
                e.prevent_default();
            }
            "k" | "K" => {
                cursor.set(step_cursor(at, -1, ids.len()).map(|i| ids[i].clone()));
                e.prevent_default();
            }
            "Enter" => {
                if let Some(c) = cursor.peek().clone() {
                    open.set(Some(c));
                }
                e.prevent_default();
            }
            "Escape" => {
                open.set(None);
                e.prevent_default();
            }
            _ => {}
        }
    };
    let sha_of = |repo: &str| audited_shas.get(repo).cloned().unwrap_or_default();
    rsx! {
        p { class: "ai-summary", "{summary}" }
        div { class: "queue-split",
            div { class: "queue-split-table ai-table",
                CamerataTable {
                    handle,
                    sort_enabled: true,
                    filter_enabled: true,
                    load_all: true,
                    row_cell_renderers: renderers,
                    row_class,
                    on_row_click: Callback::new(move |rid: RowId| {
                        if let Some(entry) = id_by_row.get(&rid) {
                            select.call(entry.clone());
                        }
                    }),
                }
                if hidden_all {
                    div { class: "pane-empty ai-no-match",
                        span { "{NO_MATCH}" }
                        button {
                            class: "btn-edit-sm",
                            "data-control": mark::CLEAR_FILTERS,
                            onclick: move |_| {
                                for c in call_columns() {
                                    handle.set_filter(c.id, None);
                                }
                            },
                            "Clear filters"
                        }
                    }
                }
            }
            aside {
                class: if has_detail { "finding-pane ai-detail" } else { "finding-pane finding-pane-empty ai-detail" },
                id: DETAIL_ID,
                tabindex: "0",
                "aria-label": "Call site detail",
                onkeydown: on_key,
                match detail {
                    None => rsx! {
                        p { class: "pane-empty", "Click a call site, or press J and K to move and Enter to open." }
                    },
                    Some(call) => rsx! {
                        CallDetail {
                            call: call.clone(),
                            on_view: move |p: PlaceOpen| place.set(Some(p)),
                            on_copy: move |text: String| {
                                spawn(async move {
                                    let taken = camerata_ui::platform::current().copy_text(&text).await;
                                    if let Some(toasts) = toasts {
                                        if taken {
                                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, COPIED);
                                        } else {
                                            crate::toast::push_toast(
                                                toasts,
                                                crate::toast::ToastKind::Error,
                                                "The entry could not be copied: nothing took the clipboard.",
                                            );
                                        }
                                    }
                                });
                            },
                            on_open: move |d: Door| {
                                if let Some(mut door) = door {
                                    door.0.set(Some(d));
                                }
                            },
                            on_close: move |()| open.set(None),
                        }
                    },
                }
            }
        }
        if let Some(p) = place() {
            super::place_viewer::PlaceViewer {
                sha: sha_of(&p.repo),
                project_id: project_id.clone(),
                on_close: Callback::new(move |()| place.set(None)),
                place: p,
            }
        }
    }
}

/// One call site's detail: its facts, the findings at it and the three buttons.
#[component]
fn CallDetail(
    call: AiCallSite,
    on_view: Callback<PlaceOpen>,
    on_copy: Callback<String>,
    on_open: Callback<Door>,
    on_close: Callback<()>,
) -> Element {
    let place = PlaceOpen {
        repo: call.repo.clone(),
        path: call.file.clone(),
        line: call.line as usize,
    };
    let text = copy_text(&call);
    rsx! {
        div { class: "ai-detail-body", "data-entry": "{call.entry_id}",
            dl { class: "ai-facts",
                for l in detail_lines(&call) {
                    dt { "{l.label}" }
                    dd { "{l.text}" }
                }
            }
            div { class: "ai-detail-actions",
                button {
                    class: "btn-edit-sm",
                    "data-control": mark::OPEN_IN_VIEWER,
                    onclick: move |_| on_view.call(place.clone()),
                    "Open in viewer"
                }
                button {
                    class: "btn-edit-sm",
                    "data-control": mark::COPY_ENTRY,
                    onclick: move |_| on_copy.call(text.clone()),
                    "Copy entry"
                }
                button {
                    class: "btn-edit-sm",
                    "data-control": mark::CLOSE_DETAIL,
                    title: "Close the detail (Esc)",
                    onclick: move |_| on_close.call(()),
                    "Close"
                }
            }
            h4 { "Findings at this call ({call.finding_count})" }
            if call.findings.is_empty() {
                p { class: "pane-empty ai-no-finding", "{NO_FINDING_AT_CALL}" }
            } else {
                ul { class: "ai-findings-at-call",
                    for f in call.findings.clone() {
                        li { key: "{f.key}",
                            span { "{finding_line(&f)}" }
                            " "
                            button {
                                class: "btn-edit-sm",
                                "data-control": mark::OPEN_FINDING,
                                title: "Open this finding in the Tree",
                                onclick: move |_| on_open.call(door_of(&f)),
                                "Open"
                            }
                        }
                    }
                }
            }
        }
    }
}

fn finding_columns() -> Vec<ColumnDef<AiFindingRow>> {
    vec![
        ColumnDef::new(ColumnId("rule"), "Rule", |r: &AiFindingRow| {
            CellValue::Text(r.rule.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(320.0),
        ColumnDef::new(ColumnId("severity"), "Severity", |r: &AiFindingRow| {
            CellValue::Text(r.severity.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(100.0),
        ColumnDef::new(ColumnId("decision"), "Decision", |r: &AiFindingRow| {
            CellValue::Text(r.decision.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(110.0),
        ColumnDef::new(ColumnId("file_line"), "File:line", |r: &AiFindingRow| {
            CellValue::Text(r.file_line.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(240.0),
        ColumnDef::new(ColumnId("call"), "Call", |r: &AiFindingRow| {
            CellValue::Text(r.call.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(170.0),
    ]
}

/// The Findings view: the AI rules' findings with their decisions, in the same shared table. A
/// row click opens the finding in the Tree.
#[component]
fn FindingsView(rows: Vec<AiFindingRow>, doors: Vec<(String, Door)>) -> Element {
    let door = try_use_context::<DoorRequest>();
    let minted: Vec<(RowId, AiFindingRow)> = use_hook({
        let rows = rows.clone();
        move || rows.iter().map(|r| (RowId::new(), r.clone())).collect()
    });
    let handle = use_table({
        let minted = minted.clone();
        move || TableState::new(minted.clone(), finding_columns())
    });
    if rows.is_empty() {
        return rsx! { p { class: "pane-empty", "{NO_AI_FINDING}" } };
    }
    let hidden_all = filtered_sorted_pairs(&handle.signal().read()).is_empty();
    let key_by_row: std::collections::HashMap<RowId, String> =
        minted.iter().map(|(id, r)| (*id, r.key.clone())).collect();
    let doors: std::collections::HashMap<String, Door> = doors.into_iter().collect();
    rsx! {
        div { class: "ai-table",
            CamerataTable {
                handle,
                sort_enabled: true,
                filter_enabled: true,
                load_all: true,
                on_row_click: Callback::new(move |rid: RowId| {
                    let wanted = key_by_row.get(&rid).and_then(|k| doors.get(k)).cloned();
                    if let (Some(d), Some(mut door)) = (wanted, door) {
                        door.0.set(Some(d));
                    }
                }),
            }
            if hidden_all {
                div { class: "pane-empty ai-no-match",
                    span { "{NO_FINDING_MATCH}" }
                    button {
                        class: "btn-edit-sm",
                        "data-control": mark::CLEAR_FILTERS,
                        onclick: move |_| {
                            for c in finding_columns() {
                                handle.set_filter(c.id, None);
                            }
                        },
                        "Clear filters"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "ai_lane_tests.rs"]
pub(super) mod tests;
