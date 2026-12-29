//! The "Saved inspections" screen: every inspection of a project, newest first, and the way back
//! into any of them (#1189).
//!
//! The list shows each inspection's date, its state (complete, stopped, failed or running now),
//! its repositories and its count of major problems, with a count, a search, a state filter, a
//! repository filter and pages (the long-lists rule). **Open** shows one inspection's findings in
//! the review lanes, read only when it is an earlier one, with the export panel that builds its
//! client package again from its own report, the rules it ran with and the decisions it had.
//!
//! # A drop-in screen
//!
//! [`SavedInspectionsScreen`] takes the project's id and nothing else: it reads its own list, owns
//! its search, filters, page and the inspection that is open, and provides the contexts the review
//! lanes need (see [`opened::OpenedInspection`]). The Inspection screen mounts it today under the
//! saved runs panel; the "Saved inspections" sub-screen of #1178 mounts the same component, so
//! moving it changes no behaviour. `docs/NAVIGATION_MAP.md` lists it under that name.
//!
//! The list is read from the server's stores, not from the autosaved draft, so a new Propose rules
//! (which clears the draft) leaves it as it was.

mod opened;

use crate::cockpit::long_text::{LongText, RuleWords};
use camerata_ui_core::inspection_history::{
    HistoryPage, HistoryQuery, HistoryRow, HistoryState, HEADING, LEDE, SEARCH_PLACEHOLDER,
};
use dioxus::prelude::*;

/// What the screen says when the list cannot be read.
const UNREADABLE: &str = "The saved inspections could not be read.";

/// One page of the project's inspections for `query`, or the sentence that says why not: the
/// server's own when it refused, else [`UNREADABLE`].
pub(super) async fn fetch_history(
    project_id: &str,
    query: &HistoryQuery,
) -> Result<HistoryPage, String> {
    let qs = query.to_query_string();
    let url = format!(
        "{}/api/projects/{}/inspection-history{}{}",
        crate::bff_base(),
        project_id,
        if qs.is_empty() { "" } else { "?" },
        qs
    );
    let resp = reqwest::get(url)
        .await
        .map_err(|_| UNREADABLE.to_string())?;
    if resp.status().is_success() {
        return resp
            .json::<HistoryPage>()
            .await
            .map_err(|_| UNREADABLE.to_string());
    }
    Err(resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(String::from))
        .unwrap_or_else(|| UNREADABLE.to_string()))
}

/// The "Saved inspections" screen of one project. See the module docs.
#[component]
pub(crate) fn SavedInspectionsScreen(project_id: String) -> Element {
    let query = use_signal(HistoryQuery::default);
    // The inspection that is open: its row, so the header can say which one it is.
    let mut open = use_signal(|| Option::<HistoryRow>::None);
    let mut epoch = use_signal(|| 0u32);
    let id_for_read = project_id.clone();
    let page = use_resource(move || {
        let id = id_for_read.clone();
        async move {
            let _ = epoch();
            let q = query();
            fetch_history(&id, &q).await
        }
    });

    if let Some(row) = open.read().clone() {
        return rsx! {
            div { class: "saved-inspections-screen", "data-screen": "saved-inspections",
                opened::OpenedInspection {
                    key: "{row.id}",
                    project_id: project_id.clone(),
                    row,
                    on_back: move |()| open.set(None),
                }
            }
        };
    }

    let body = page.read().clone();
    rsx! {
        div { class: "saved-inspections-screen", "data-screen": "saved-inspections",
            h3 { class: "history-heading", "{HEADING}" }
            p { class: "history-lede", "{LEDE}" }
            match body {
                None => rsx! { p { class: "history-loading", "Loading the saved inspections" } },
                Some(Err(message)) => rsx! {
                    div { class: "history-error", role: "alert",
                        span { class: "history-error-msg", RuleWords { text: message.clone() } }
                        button {
                            class: "btn-edit-sm history-retry",
                            onclick: move |_| epoch += 1,
                            "Retry"
                        }
                    }
                },
                Some(Ok(page)) => rsx! {
                    {list(page, query, open)}
                },
            }
        }
    }
}

/// The controls, the table and the paging of one page of the list.
fn list(
    page: HistoryPage,
    mut query: Signal<HistoryQuery>,
    open: Signal<Option<HistoryRow>>,
) -> Element {
    let current = query();
    let state_value = current.state.map_or("", HistoryState::word).to_string();
    let repo_value = current.repo.clone().unwrap_or_default();
    let empty = page.empty_text();
    rsx! {
        div { class: "history-controls",
            span { class: "history-count", role: "status", "{page.count_line()}" }
            input {
                "data-esc": crate::cockpit::esc::KEEPS_ESC_WITH_TEXT,
                class: "history-search",
                r#type: "search",
                placeholder: SEARCH_PLACEHOLDER,
                "aria-label": "Search the saved inspections",
                value: "{current.q}",
                oninput: move |e| {
                    let mut next = query();
                    next.q = e.value();
                    next.page = 1;
                    query.set(next);
                },
            }
            select {
                class: "history-filter-state",
                "aria-label": "Filter by state",
                value: "{state_value}",
                onchange: move |e| {
                    let mut next = query();
                    next.state = HistoryState::ALL.into_iter().find(|s| s.word() == e.value());
                    next.page = 1;
                    query.set(next);
                },
                option { value: "", "All states" }
                for state in HistoryState::ALL {
                    option {
                        key: "{state.word()}",
                        value: "{state.word()}",
                        selected: state_value == state.word(),
                        "{state.label()} ({page.counts.of(state)})"
                    }
                }
            }
            select {
                class: "history-filter-repo",
                "aria-label": "Filter by repository",
                value: "{repo_value}",
                onchange: move |e| {
                    let mut next = query();
                    next.repo = Some(e.value()).filter(|r| !r.is_empty());
                    next.page = 1;
                    query.set(next);
                },
                option { value: "", "All repositories" }
                for repo in page.repos.iter() {
                    option { key: "{repo}", value: "{repo}", selected: &repo_value == repo, "{repo}" }
                }
            }
            if current.narrows() {
                button {
                    class: "btn-edit-sm history-clear",
                    onclick: move |_| query.set(HistoryQuery::default()),
                    "Clear"
                }
            }
        }
        if let Some(text) = empty {
            p { class: "history-empty", "{text}" }
        } else {
            table { class: "history-table",
                thead {
                    tr {
                        th { "Date" }
                        th { "State" }
                        th { "Repositories" }
                        th { "Major problems" }
                        th { "" }
                    }
                }
                tbody {
                    for row in page.rows.iter().cloned() {
                        {history_row(row, open)}
                    }
                }
            }
            div { class: "history-paging",
                button {
                    class: "btn-edit-sm history-prev",
                    disabled: !page.has_previous(),
                    onclick: move |_| {
                        let mut next = query();
                        next.page = page.page.saturating_sub(1).max(1);
                        query.set(next);
                    },
                    "Previous"
                }
                span { class: "history-page", "{page.page_line()}" }
                button {
                    class: "btn-edit-sm history-next",
                    disabled: !page.has_next(),
                    onclick: move |_| {
                        let mut next = query();
                        next.page = page.page + 1;
                        query.set(next);
                    },
                    "Next"
                }
            }
        }
    }
}

/// One row of the table.
fn history_row(row: HistoryRow, mut open: Signal<Option<HistoryRow>>) -> Element {
    let state_class = format!("history-state history-state-{}", row.state.word());
    let for_open = row.clone();
    rsx! {
        tr { key: "{row.id}", class: "history-row", "data-inspection": "{row.id}",
            td { class: "history-date", "{row.date_text()}" }
            td { class: "{state_class}", "{row.state.label()}" }
            td { class: "history-repos",
                LongText { text: row.repos_text() }
                if let Some(why) = row.why_not_open.clone() {
                    div { class: "history-why", RuleWords { text: why } }
                }
            }
            td { class: "history-majors", "{row.major_text()}" }
            td { class: "history-actions",
                button {
                    class: "btn-edit-sm history-open",
                    disabled: !row.can_open,
                    onclick: move |_| open.set(Some(for_open.clone())),
                    "Open"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
