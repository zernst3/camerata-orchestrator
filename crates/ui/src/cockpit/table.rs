//! `CamerataTable`: the single, central wrapper around chorale's headless
//! [`Table`](chorale_dioxus::Table).
//!
//! Every cockpit table used to call chorale's `Table { … }` directly and repeat
//! the same house settings on each call: `theme: Theme::Dark`, `sticky_header:
//! true`, the sort/filter flags, and — for grouped tables — the
//! `set_grouping(...) + collapse_all_groups()` collapse-by-default step. That
//! drift-prone duplication now lives here, in ONE place. Call sites pass only
//! what genuinely varies per table.
//!
//! This is a THIN wrapper, not a reimplementation: it forwards to chorale's
//! `Table` and keeps chorale's exact API surface for the props it exposes. The
//! only behaviour it ADDS is:
//!
//!   * common defaults — `theme: Theme::Dark`, `sticky_header: true`; and
//!   * collapse-by-default — pass `group_by` and the wrapper groups the table
//!     and collapses every group on mount.
//!
//! ## Collapse needs no page-size workaround
//!
//! Before chorale 0.3.0, `collapse_all_groups` only saw the groups on the current page, so
//! this wrapper raised the page size first. chorale 0.3.0 collapses every group on every
//! page, so that bump is gone. Loading every row into one view is a separate need (a keyboard
//! cursor walks all of them, and a paged select-all would select only a page), so a grouped
//! table still does it, and an ungrouped one asks with `load_all`.

use super::{ColumnId, PaginationMode, RowCellRenderers, RowClass, RowId, Table, Theme};
use camerata_ui_core::table_widths;
use chorale_dioxus::{GroupHeaderContext, UseTableHandle};
use dioxus::prelude::*;

/// The page size of a table that shows every row in one view (`load_all`). Large enough to hold
/// any realistic single-screen dataset (the cockpit tables are bounded by a project's rules or a
/// repo's findings). It is a "no pages" setting, not part of collapsing groups.
pub(super) const LOAD_ALL_PAGE_SIZE: usize = 5000;

/// The page size a table that shows every row in one view needs for `rows` rows: the usual
/// `LOAD_ALL_PAGE_SIZE`, or the row count when there are more (a grouped table is one view, and
/// a view of 5,000 rows would otherwise drop the rest without a word, #1137).
pub(super) fn page_size_for(rows: usize) -> usize {
    rows.max(LOAD_ALL_PAGE_SIZE)
}

/// Group `handle`'s table by `group_by` (outermost first; empty = a flat list) and collapse every
/// group: the sequence [`CamerataTable`] runs on mount, as one function so a table that is
/// re-grouped later (the Queue's order presets) goes through the SAME steps in the SAME order.
/// Setting the grouping re-opens every group, which is why the collapse comes last; a caller that
/// needs one row visible opens just the groups that hold it.
///
/// With `load_all` every row is loaded into one view (no pages) first.
pub(super) fn apply_grouping<TRow: Clone + 'static>(
    handle: UseTableHandle<TRow>,
    group_by: &[ColumnId],
    load_all: bool,
) {
    handle.set_grouping(group_by.to_vec());
    if load_all {
        handle.set_pagination_mode(PaginationMode::InfiniteScroll);
        let rows = handle.signal().peek().rows.len();
        let _ = handle.set_page_size(page_size_for(rows));
    }
    handle.collapse_all_groups();
}

/// The ids of every column of `handle`'s table.
fn column_ids<TRow: Clone + 'static>(handle: UseTableHandle<TRow>) -> Vec<(ColumnId, String)> {
    handle
        .signal()
        .read()
        .columns
        .iter()
        .map(|c| (c.id, c.id.0.to_string()))
        .collect()
}

/// Apply the widths saved as `text` (see [`table_widths::decode`]) to `handle`'s columns. Text
/// that is unreadable, a column the table no longer has and a width that is not keepable are all
/// skipped: the column keeps its default width.
pub(super) fn apply_saved_widths<TRow: Clone + 'static>(handle: UseTableHandle<TRow>, text: &str) {
    let columns = column_ids(handle);
    let known: Vec<String> = columns.iter().map(|(_, name)| name.clone()).collect();
    for (name, width) in table_widths::decode(text, &known) {
        if let Some((id, _)) = columns.iter().find(|(_, n)| *n == name) {
            let _ = handle.set_column_width(*id, width);
        }
    }
}

/// Drop every dragged width of `handle`'s table: each column goes back to its default.
pub(super) fn reset_widths<TRow: Clone + 'static>(handle: UseTableHandle<TRow>) {
    for (id, _) in column_ids(handle) {
        handle.reset_column_width(id);
    }
}

/// The dragged widths of `handle`'s table, by column name.
fn dragged_widths<TRow: Clone + 'static>(handle: UseTableHandle<TRow>) -> Vec<(String, f64)> {
    handle
        .signal()
        .read()
        .column_widths
        .iter()
        .map(|(id, w)| (id.0.to_string(), *w))
        .collect()
}

/// The script that reads a view's saved widths and sends them back as text (or null).
fn read_widths_js(storage_key: &str) -> String {
    let key = serde_json::to_string(storage_key).unwrap_or_default();
    format!(
        "var v = null; try {{ v = localStorage.getItem({key}); }} catch (e) {{}} dioxus.send(v);"
    )
}

/// The script that keeps `text` as a view's widths, or forgets them when `text` is the empty
/// object (a reset leaves no key behind).
fn write_widths_js(storage_key: &str, text: &str) -> String {
    let key = serde_json::to_string(storage_key).unwrap_or_default();
    if text == "{}" {
        return format!("try {{ localStorage.removeItem({key}); }} catch (e) {{}}");
    }
    let value = serde_json::to_string(text).unwrap_or_default();
    format!("try {{ localStorage.setItem({key}, {value}); }} catch (e) {{}}")
}

/// The DOM id chorale gives the checkbox of the group `key`. It puts the "partly ticked" look on
/// that box only when the header is first drawn, so [`sync_group_boxes_js`] finds the box by it.
fn group_box_id(key: &chorale_core::GroupKey) -> String {
    let safe: String = key
        .to_string()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("chorale-grp-cb-{safe}")
}

/// The boxes of the groups that are ticked in part, in a fixed order.
fn partly_ticked_boxes(
    states: &std::collections::HashMap<chorale_core::GroupKey, chorale_core::GroupSelectionState>,
) -> Vec<String> {
    let mut ids: Vec<String> = states
        .iter()
        .filter(|(_, state)| matches!(state, chorale_core::GroupSelectionState::Partial))
        .map(|(key, _)| group_box_id(key))
        .collect();
    ids.sort();
    ids
}

/// The script that gives every group box of the table `scope` its look: partly ticked for the
/// boxes of `partly`, plain for every other one. The look is a property of the box and no
/// attribute, so it cannot be drawn with the page.
fn sync_group_boxes_js(scope: &str, partly: &[String]) -> String {
    let scope = serde_json::to_string(scope).unwrap_or_default();
    let partly = serde_json::to_string(partly).unwrap_or_default();
    format!(
        "var root = document.getElementById({scope}); var partly = {partly}; \
         if (root) {{ root.querySelectorAll('input[id^=\"chorale-grp-cb-\"]').forEach(function (b) \
         {{ b.indeterminate = partly.indexOf(b.id) >= 0; }}); }}"
    )
}

/// The next table's number, so each table's group boxes are found inside that table.
static NEXT_TABLE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// What a table with no row says unless its screen has better words.
pub(super) const NOTHING_HERE: &str = "Nothing to show here yet.";

/// What a table says that holds only the rows its screen's own filters let through, when they let
/// none through.
pub(super) const NO_MATCH: &str = "No rows match the current filter.";

/// The words of a table that shows no row: `empty` when it holds none, else chorale's own
/// sentence, that no row matches the filter.
fn table_labels(rows: usize, empty: &str) -> chorale_core::Labels {
    let mut labels = chorale_core::Labels::default();
    if rows == 0 {
        labels.no_rows_label = empty.to_string();
    }
    labels
}

/// The central Camerata table. Wraps chorale's [`Table`] and applies the house
/// defaults (`Theme::Dark`, `sticky_header`). Pass only what varies per table.
///
/// Defaults match the most common call-site shape, so an omitted prop behaves as
/// it did before migration:
///   * `sort_enabled` defaults to `true` (every cockpit table sorts);
///   * `filter_enabled`, `selection_enabled`, `resize_enabled`,
///     `group_expand_toggle` default to `false`;
///   * `row_cell_renderers` / `row_class` default to empty (no override);
///   * `on_row_click` defaults to `None` (no row-click handler);
///   * `group_by` defaults to empty (ungrouped — no collapse-on-mount).
///
/// When `group_by` is non-empty the wrapper, ONCE on mount, groups the table by
/// those columns and collapses every group (the collapse-by-default behaviour),
/// See this module's docs.
#[component]
pub(super) fn CamerataTable<TRow: Clone + PartialEq + 'static>(
    /// The reactive table handle from `use_table`.
    handle: UseTableHandle<TRow>,
    /// Show sort arrows / sortable headers. Defaults to `true`.
    #[props(default = true)]
    sort_enabled: bool,
    /// Show the per-column filter row. Defaults to `false`.
    #[props(default = false)]
    filter_enabled: bool,
    /// Show the selection checkbox column. Defaults to `false`.
    #[props(default = false)]
    selection_enabled: bool,
    /// Show column-resize handles. Defaults to `false`.
    #[props(default = false)]
    resize_enabled: bool,
    /// Show the grouped expand-all / collapse-all toggle. Defaults to `false`.
    /// No-op unless the table is grouped.
    #[props(default = false)]
    group_expand_toggle: bool,
    /// Per-column full-row renderers (pass-through). Defaults to empty.
    #[props(default)]
    row_cell_renderers: RowCellRenderers<TRow>,
    /// Per-row conditional CSS class (pass-through). Defaults to none.
    #[props(default)]
    row_class: RowClass<TRow>,
    /// Row-click handler (pass-through). Defaults to `None`.
    #[props(default)]
    on_row_click: Option<Callback<RowId>>,
    /// Columns to group by. When non-empty, the table is grouped by these (in
    /// order) AND every group is collapsed on mount. Empty (default) = ungrouped.
    #[props(default)]
    group_by: Vec<ColumnId>,
    /// Load every row into one view (no pages) even when ungrouped, for a flat list a keyboard
    /// cursor must be able to walk end to end. Grouped tables always do (a non-empty `group_by`
    /// implies it). Defaults to `false`.
    #[props(default = false)]
    load_all: bool,
    /// Draws the content of every group header (chorale's `group_header_renderer`). The chevron
    /// and the group checkbox stay chorale's; this is the host content beside them. Defaults to
    /// chorale's own label.
    #[props(default)]
    group_header_renderer: Option<Callback<GroupHeaderContext, Element>>,
    /// The name of this table's view (#1137). When set, the widths a reviewer drags are kept in
    /// the app's storage under this name, restored on the next load, and a "Reset widths" control
    /// clears them. One name per view, never shared. `None` (default) keeps nothing.
    #[props(default)]
    widths_key: Option<String>,
    /// Groups to leave open after the collapse-by-default on mount (#1137): the review table
    /// mounts with the groups the tree has open already open. Ignored unless grouped.
    #[props(default)]
    open_groups: Vec<chorale_core::GroupKey>,
    /// What the table says when it holds no row at all. A filter hides nothing then, so it never
    /// says that one does.
    #[props(default = NOTHING_HERE.to_string())]
    empty_text: String,
) -> Element {
    let table_id = use_hook(|| {
        let n = NEXT_TABLE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("camerata-table-{n}")
    });
    {
        let table_id = table_id.clone();
        use_effect(move || {
            if !selection_enabled {
                return;
            }
            if handle.signal().read().grouping.is_empty() {
                return;
            }
            // Reading the states subscribes, so every tick of a row puts the boxes right.
            let partly = partly_ticked_boxes(&handle.group_selection_states());
            let _ = dioxus::document::eval(&sync_group_boxes_js(&table_id, &partly));
        });
    }
    // Collapse-by-default, ONCE on mount, for grouped tables. Ungrouped tables (`group_by` empty)
    // skip this entirely and keep chorale's default pagination, unless `load_all`.
    {
        let group_by = group_by;
        use_hook(move || {
            if !group_by.is_empty() || load_all {
                // A grouped table loads every row into one view, as it always did: a paged
                // select-all would select only the current page.
                apply_grouping(handle, &group_by, load_all || !group_by.is_empty());
                for key in open_groups {
                    handle.toggle_group(key);
                }
            }
        });
    }

    // Saved widths (#1137): read once on mount, and written whenever a drag or a reset changes
    // them. Nothing is written before the read has come back, so a slow read cannot be undone by
    // the first write.
    let mut widths_restored = use_signal(|| false);
    let mut last_written = use_signal(String::new);
    let storage_key = widths_key.as_deref().map(table_widths::storage_key);
    {
        let storage_key = storage_key.clone();
        use_hook(move || {
            let Some(key) = storage_key else {
                return;
            };
            spawn(async move {
                let mut ev = dioxus::document::eval(&read_widths_js(&key));
                if let Ok(Some(text)) = ev.recv::<Option<String>>().await {
                    apply_saved_widths(handle, &text);
                    last_written.set(text);
                }
                widths_restored.set(true);
            });
        });
    }
    {
        let storage_key = storage_key.clone();
        use_effect(move || {
            let Some(key) = storage_key.clone() else {
                return;
            };
            let widths = dragged_widths(handle);
            if !widths_restored() {
                return;
            }
            let text = table_widths::encode(&widths);
            if text == *last_written.peek() {
                return;
            }
            last_written.set(text.clone());
            let _ = dioxus::document::eval(&write_widths_js(&key, &text));
        });
    }
    let row_count = handle.signal().read().rows.len();
    let has_dragged = !handle.signal().read().column_widths.is_empty();

    rsx! {
        if resize_enabled && storage_key.is_some() {
            div {
                class: "table-widths-bar",
                // A key pressed on this bar is the bar's: the lane's keys must not see it.
                onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
                button {
                    class: "btn-edit-sm table-widths-reset",
                    "data-control": "reset-widths",
                    title: "Put every column back to its own width",
                    disabled: !has_dragged,
                    onclick: move |_| reset_widths(handle),
                    "{table_widths::RESET_LABEL}"
                }
            }
        }
        // Only a place to find this table's group boxes: it has no box of its own.
        div { id: "{table_id}", style: "display: contents;",
            Table {
                handle,
                sort_enabled,
                filter_enabled,
                selection_enabled,
                resize_enabled,
                group_expand_toggle,
                row_cell_renderers,
                row_class,
                on_row_click,
                group_header_renderer,
                labels: table_labels(row_count, &empty_text),
                // House defaults — set in ONE place so every cockpit table matches.
                sticky_header: true,
                theme: Theme::Dark,
            }
        }
    }
}

#[cfg(test)]
mod render_tests {
    //! Tier-1 dioxus-ssr render tests for `CamerataTable` (see docs/UI_TESTING.md).
    //!
    //! `CamerataTable` is generic over `TRow` and takes a `UseTableHandle<TRow>`,
    //! which can only be minted by the `use_table` hook from inside the VirtualDom
    //! runtime. So the harness root mints the handle itself (with a tiny test row
    //! type + columns) and forwards it to the component, exactly like the real call
    //! sites in `rules.rs` / `scan.rs`. We assert the static SHAPE chorale renders:
    //! the column header labels in the sticky header. This catches the
    //! "the wrapper stopped forwarding columns / the table vanished" class of bug.
    //!
    //! These cover both the ungrouped path (`group_by` empty -> no collapse-on-mount)
    //! and the grouped path (`group_by` non-empty -> the collapse
    //! sequence in the `use_hook`), so the grouping branch is exercised under render.

    use super::{CamerataTable, ColumnId, RowId};
    use chorale_core::{CellValue, ColumnDef, TableState};
    use chorale_dioxus::use_table;
    use dioxus::prelude::*;

    /// Minimal renderable row type for the table-under-test.
    #[derive(Clone, PartialEq)]
    struct Row {
        name: String,
        domain: String,
    }

    /// Two columns whose header labels we assert in the rendered HTML. The
    /// "domain" column is also what the grouped harness groups by, matching the
    /// real custom-rules table.
    fn columns() -> Vec<ColumnDef<Row>> {
        vec![
            ColumnDef::new(ColumnId("name"), "Name", |r: &Row| {
                CellValue::Text(r.name.clone())
            })
            .sortable(),
            ColumnDef::new(ColumnId("domain"), "Domain", |r: &Row| {
                CellValue::Text(r.domain.clone())
            })
            .sortable(),
        ]
    }

    fn rows() -> Vec<(RowId, Row)> {
        vec![
            (
                RowId::new(),
                Row {
                    name: "alpha".into(),
                    domain: "rust".into(),
                },
            ),
            (
                RowId::new(),
                Row {
                    name: "beta".into(),
                    domain: "js".into(),
                },
            ),
        ]
    }

    /// Ungrouped harness: `group_by` defaults to empty, so the collapse-on-mount
    /// `use_hook` is a no-op and the table keeps chorale's default pagination.
    fn ungrouped_harness() -> Element {
        let handle = use_table(|| TableState::new(rows(), columns()));
        rsx! {
            CamerataTable { handle }
        }
    }

    /// Grouped harness: passing `group_by` drives the collapse
    /// sequence in the wrapper's `use_hook`, exercising that branch under render.
    fn grouped_harness() -> Element {
        let handle = use_table(|| TableState::new(rows(), columns()));
        rsx! {
            CamerataTable {
                handle,
                selection_enabled: true,
                group_by: vec![ColumnId("domain")],
            }
        }
    }

    /// A table that holds no row, with and without a filter set, and one whose filter hides all.
    fn words_of(rows: Vec<(RowId, Row)>, filtered: bool) -> String {
        #[component]
        fn Harness(rows: Vec<(RowId, Row)>, filtered: bool) -> Element {
            let handle = use_table(move || TableState::new(rows.clone(), columns()));
            use_hook(|| {
                if filtered {
                    handle.set_filter(
                        ColumnId("name"),
                        Some(chorale_core::FilterValue::Text("no such name".into())),
                    );
                }
            });
            rsx! { CamerataTable { handle, empty_text: "No rules saved yet." } }
        }
        let mut vdom = VirtualDom::new_with_props(Harness, HarnessProps { rows, filtered });
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    #[test]
    fn an_empty_table_never_blames_a_filter() {
        for filtered in [false, true] {
            let html = words_of(Vec::new(), filtered);
            assert!(html.contains("No rules saved yet."), "{html}");
            assert!(!html.contains("filter."), "{html}");
        }
        let hidden = words_of(rows(), true);
        assert!(
            hidden.contains("No rows match the current filter."),
            "{hidden}"
        );
        let mut vdom = VirtualDom::new(|| {
            let handle = use_table(|| TableState::new(Vec::<(RowId, Row)>::new(), columns()));
            rsx! { CamerataTable { handle } }
        });
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains(super::NOTHING_HERE), "{html}");
    }

    #[test]
    fn a_group_ticked_in_part_is_the_only_one_that_looks_so() {
        use chorale_core::{GroupKey, GroupSelectionState};
        let states = [
            (
                GroupKey::from_values(&["a b"]),
                GroupSelectionState::Partial,
            ),
            (GroupKey::from_values(&["all"]), GroupSelectionState::All),
            (GroupKey::from_values(&["none"]), GroupSelectionState::None),
        ]
        .into_iter()
        .collect();
        let partly = super::partly_ticked_boxes(&states);
        assert_eq!(partly.len(), 1, "{partly:?}");
        assert!(partly[0].starts_with("chorale-grp-cb-a_b"), "{partly:?}");
        let js = super::sync_group_boxes_js("camerata-table-7", &partly);
        assert!(js.contains("getElementById(\"camerata-table-7\")"), "{js}");
        assert!(js.contains(&partly[0]), "{js}");
    }

    #[test]
    fn renders_column_headers_ungrouped() {
        let mut vdom = VirtualDom::new(ungrouped_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        // chorale renders each column's header label inside a <th>. The wrapper
        // forwarding the columns through is the contract under test.
        assert!(html.contains("Name"), "missing 'Name' header in:\n{html}");
        assert!(
            html.contains("Domain"),
            "missing 'Domain' header in:\n{html}"
        );
        // House default: the wrapper always sets sticky_header: true. chorale's
        // sticky header emits position: sticky on the header element.
        assert!(
            html.contains("sticky"),
            "sticky_header default not applied (no 'sticky' in markup):\n{html}"
        );
    }

    #[test]
    fn renders_column_headers_grouped() {
        // Grouping the table (group_by non-empty) must still render the full
        // header set; the collapse-on-mount sequence must not drop the columns.
        let mut vdom = VirtualDom::new(grouped_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("Name"), "missing 'Name' header in:\n{html}");
        assert!(
            html.contains("Domain"),
            "missing 'Domain' header in:\n{html}"
        );
    }
    thread_local! {
        static HANDLE: std::cell::RefCell<Option<chorale_dioxus::UseTableHandle<Row>>> =
            const { std::cell::RefCell::new(None) };
    }

    /// 120 one-row groups: far more than one page holds.
    fn many_groups_harness() -> Element {
        let handle = use_table(|| {
            let rows = (0..120)
                .map(|i| {
                    (
                        RowId::new(),
                        Row {
                            name: format!("n{i}"),
                            domain: format!("d{i:03}"),
                        },
                    )
                })
                .collect();
            TableState::new(rows, columns())
        });
        HANDLE.with(|h| *h.borrow_mut() = Some(handle));
        rsx! {
            CamerataTable {
                handle,
                group_expand_toggle: true,
                group_by: vec![ColumnId("domain")],
            }
        }
    }

    /// The same 120 groups on a handle that keeps chorale's default paging (no `CamerataTable`
    /// around it): the case a future paged grouped table would be in.
    fn paged_groups_harness() -> Element {
        let handle = use_table(|| {
            let rows = (0..120)
                .map(|i| {
                    (
                        RowId::new(),
                        Row {
                            name: format!("n{i}"),
                            domain: format!("d{i:03}"),
                        },
                    )
                })
                .collect();
            TableState::new(rows, columns())
        });
        use_hook(|| handle.set_grouping(vec![ColumnId("domain")]));
        HANDLE.with(|h| *h.borrow_mut() = Some(handle));
        rsx! {}
    }

    /// #800: guards the dependency, not a Queue screen (no Camerata table pages now). chorale
    /// 0.3.0's Collapse all sees every group on every page, which is why Camerata no longer
    /// widens the page before collapsing. With the reader on page 3 and every group open,
    /// Collapse all collapses all 120 groups, the ones on pages 1, 2 and 3 included.
    #[test]
    fn chorale_collapse_all_collapses_a_group_on_page_3() {
        let mut vdom = VirtualDom::new(paged_groups_harness);
        vdom.rebuild_in_place();
        let handle = HANDLE.with(|h| h.borrow().expect("harness stored the handle"));
        vdom.in_scope(ScopeId::APP, || {
            handle.expand_all_groups();
            handle.set_page(2).expect("page 3 exists");
            assert_eq!(handle.signal().read().page, 2, "on page 3");
            assert!(
                handle.signal().read().collapsed_groups.is_empty(),
                "everything open first"
            );
            handle.collapse_all_groups();
            assert_eq!(
                handle.signal().read().collapsed_groups.len(),
                120,
                "every group collapsed, not only the page's"
            );
        });
    }

    /// #1137: no table that shows every row in one view drops rows past the usual size.
    #[test]
    fn the_one_view_holds_every_row_however_many_there_are() {
        assert_eq!(super::page_size_for(0), super::LOAD_ALL_PAGE_SIZE);
        assert_eq!(super::page_size_for(4_999), super::LOAD_ALL_PAGE_SIZE);
        assert_eq!(super::page_size_for(5_000), super::LOAD_ALL_PAGE_SIZE);
        assert!(super::page_size_for(5_001) >= 5_001);
        assert!(super::page_size_for(30_000) >= 30_000);
        // The size only grows with the rows, so a read that adds rows never shrinks the view.
        assert!(super::page_size_for(30_000) >= super::page_size_for(12_000));
    }

    /// Item 1 (PR 934 round 1): a grouped table without `load_all` still loads every row into
    /// one view, as it did before chorale 0.3.0 (a paged select-all would select only a page).
    #[test]
    fn a_grouped_table_without_load_all_loads_every_row_in_one_view() {
        let mut vdom = VirtualDom::new(many_groups_harness);
        vdom.rebuild_in_place();
        let handle = HANDLE.with(|h| h.borrow().expect("harness stored the handle"));
        vdom.in_scope(ScopeId::APP, || {
            let sig = handle.signal();
            let st = sig.read();
            assert_eq!(
                st.pagination_mode,
                chorale_core::PaginationMode::InfiniteScroll
            );
            assert_eq!(st.page_size, super::LOAD_ALL_PAGE_SIZE);
        });
    }

    /// #1137: a resizable table that names its view shows "Reset widths"; one that does not
    /// (nothing is kept for it) shows none. A harness per case, since the prop is per table.
    fn widths_harness() -> Element {
        let handle = use_table(|| TableState::new(rows(), columns()));
        HANDLE.with(|h| *h.borrow_mut() = Some(handle));
        rsx! {
            CamerataTable { handle, resize_enabled: true, widths_key: "test-view".to_string() }
        }
    }

    fn unnamed_resizable_harness() -> Element {
        let handle = use_table(|| TableState::new(rows(), columns()));
        rsx! { CamerataTable { handle, resize_enabled: true } }
    }

    #[test]
    fn a_resizable_table_with_a_view_name_offers_reset_widths() {
        let mut vdom = VirtualDom::new(widths_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("Reset widths"), "no control in:\n{html}");
        assert!(
            html.contains("data-control=\"reset-widths\""),
            "no hook for the click test in:\n{html}"
        );
    }

    #[test]
    fn with_no_dragged_width_the_reset_control_is_off() {
        let mut vdom = VirtualDom::new(widths_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        let at = html
            .find("data-control=\"reset-widths\"")
            .expect("the control");
        let open = html[..at].rfind("<button").expect("a button");
        let close = at + html[at..].find('>').expect("the tag ends");
        assert!(
            html[open..close].contains("disabled"),
            "nothing to reset, so the control is off:\n{}",
            &html[open..close]
        );
    }

    #[test]
    fn a_table_with_no_view_name_keeps_nothing_and_offers_no_reset() {
        let mut vdom = VirtualDom::new(unnamed_resizable_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(!html.contains("Reset widths"), "{html}");
    }

    #[test]
    fn a_dragged_width_is_applied_to_the_known_column_only() {
        let mut vdom = VirtualDom::new(widths_harness);
        vdom.rebuild_in_place();
        let handle = HANDLE.with(|h| h.borrow().expect("harness stored the handle"));
        vdom.in_scope(ScopeId::APP, || {
            super::apply_saved_widths(handle, "{\"name\": 321, \"gone\": 500, \"domain\": 9}");
            let sig = handle.signal();
            let st = sig.read();
            assert_eq!(st.column_widths.get(&ColumnId("name")), Some(&321.0));
            assert_eq!(
                st.column_widths.len(),
                1,
                "an unknown column and a sliver are dropped"
            );
        });
    }

    #[test]
    fn resetting_clears_every_dragged_width() {
        let mut vdom = VirtualDom::new(widths_harness);
        vdom.rebuild_in_place();
        let handle = HANDLE.with(|h| h.borrow().expect("harness stored the handle"));
        vdom.in_scope(ScopeId::APP, || {
            super::apply_saved_widths(handle, "{\"name\": 321, \"domain\": 200}");
            assert_eq!(handle.signal().read().column_widths.len(), 2);
            super::reset_widths(handle);
            assert!(handle.signal().read().column_widths.is_empty());
        });
    }
}
