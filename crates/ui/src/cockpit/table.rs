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
use chorale_dioxus::{GroupHeaderContext, UseTableHandle};
use dioxus::prelude::*;

/// The page size of a table that shows every row in one view (`load_all`). Large enough to hold
/// any realistic single-screen dataset (the cockpit tables are bounded by a project's rules or a
/// repo's findings). It is a "no pages" setting, not part of collapsing groups.
pub(super) const LOAD_ALL_PAGE_SIZE: usize = 5000;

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
        let _ = handle.set_page_size(LOAD_ALL_PAGE_SIZE);
    }
    handle.collapse_all_groups();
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
) -> Element {
    // Collapse-by-default, ONCE on mount, for grouped tables. Ungrouped tables (`group_by` empty)
    // skip this entirely and keep chorale's default pagination, unless `load_all`.
    {
        let group_by = group_by;
        use_hook(move || {
            if !group_by.is_empty() || load_all {
                // A grouped table loads every row into one view, as it always did: a paged
                // select-all would select only the current page.
                apply_grouping(handle, &group_by, load_all || !group_by.is_empty());
            }
        });
    }

    rsx! {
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
            // House defaults — set in ONE place so every cockpit table matches.
            sticky_header: true,
            theme: Theme::Dark,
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
}
