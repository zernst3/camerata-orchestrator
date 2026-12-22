//! The review table (#1137): every site of the inspection as ONE chorale table.
//!
//! The Tree lane used to draw a tree of node headers, each with its own little site table (its
//! own header row, fixed widths, no resizing). It is now one [`CamerataTable`]: one header for
//! the whole table, resizable columns whose widths are kept per view, a "Reset widths" control,
//! and the category, the rule and the sub-group as nested group headers of one line each.
//!
//! What stays the tree's: [`TreeState`] still owns the cursor, the open set, the ticks, the
//! decisions and the pages. This module draws that state and sends what the reviewer does back
//! through callbacks; it decides nothing. The two open sets (the tree's and the table's) are
//! brought together by `camerata_ui_core::tree::table::open_sync`.
//!
//! A chorale cell renderer is `Fn + Send + Sync`, so it cannot hold a Dioxus `Callback`. The
//! two cells that act (the tick of an outlier and the pointer to the row that carries a rule)
//! write one [`CellAction`] to a global signal, and the table reads it back and calls its
//! callbacks.

use std::cell::{Cell, RefCell};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use camerata_api_types::review_view::{SiteRow, TreeNodeView};
use camerata_ui_core::tree::order::ReviewOrder;
use camerata_ui_core::tree::state::{Load, LoadedSites, TreeIndex, TreeRef, TreeState};
use camerata_ui_core::tree::table::{group_path, open_sync, ordered_sites};
use camerata_ui_core::tree::views::{Chip, StateTab, ViewState};
use camerata_ui_core::tree::{
    count_terms, decision_cell, dom_token, file_line, is_fully_decided, is_outlier, kind_tag_of,
    marker_cell, severity_badge, severity_label, stage1_cell, stage2_cell, thousands, CountTone,
    DecisionTone,
};
use chorale_core::GroupKey;
use chorale_dioxus::GroupHeaderContext;
use dioxus::prelude::*;

use super::super::scan::kind_chip_parts;
use super::super::table::CamerataTable;
use super::super::{CellValue, ColumnDef, ColumnId, RowCellRenderer, RowCellRenderers, RowClass};
use super::super::{RowId, TableState};
use super::review_window::{self, Hold, Line};

#[cfg(test)]
thread_local! {
    /// The table's handle, for a test that reads its state after the effects ran.
    pub(crate) static TEST_HANDLE: std::cell::RefCell<Option<chorale_dioxus::UseTableHandle<ReviewRow>>> =
        const { std::cell::RefCell::new(None) };
}

/// The height of the table's own scroller (chorale's default).
pub(crate) const TABLE_HEIGHT: f64 = 500.0;

/// What a button that needs every finding says while some are still loading (#1587).
pub(crate) const LOADING_FIRST: &str = "Loading the rest first";

/// The name of this table's view for the saved column widths.
pub(crate) const WIDTHS_KEY: &str = "review";

pub(super) const COL_CATEGORY: ColumnId = ColumnId("category");
pub(super) const COL_RULE: ColumnId = ColumnId("rule");
pub(super) const COL_GROUP: ColumnId = ColumnId("group");
const COL_TICK: ColumnId = ColumnId("tick");
const COL_MARKERS: ColumnId = ColumnId("markers");
const COL_SEVERITY: ColumnId = ColumnId("severity");
const COL_KIND: ColumnId = ColumnId("kind");
const COL_LOC: ColumnId = ColumnId("loc");
const COL_HEADLINE: ColumnId = ColumnId("headline");
const COL_S1: ColumnId = ColumnId("s1");
const COL_S2: ColumnId = ColumnId("s2");
const COL_DECISION: ColumnId = ColumnId("decision");
const COL_ASK: ColumnId = ColumnId("ask");

/// Where the rows of one sub-group sit: the sub-group they were read under, and the three groups
/// above a row with the keys the table knows them by. One for all the rows of the sub-group, so
/// 30,000 rows do not hold 30,000 copies of the same ids (#1587).
#[derive(PartialEq, Debug)]
pub(crate) struct GroupAt {
    pub node: String,
    pub path: [String; 3],
    pub keys: [GroupKey; 3],
}

impl GroupAt {
    fn of(index: &TreeIndex, node: &str) -> Self {
        let path = group_path(index, node);
        let keys = [1, 2, 3].map(|n| GroupKey::from_values(&path[..n]));
        Self {
            node: node.to_string(),
            path,
            keys,
        }
    }
}

/// One row of the table: a site (shared with the state that read it), where it sits, and what the
/// screen needs to know about it that is not on the site. Whether the cursor is on it is not
/// here: a cursor move must not change a row of the table (#1587).
#[derive(Clone, Debug)]
pub(crate) struct ReviewRow {
    pub at: Arc<GroupAt>,
    pub row: Arc<SiteRow>,
    pub ticked: bool,
}

impl PartialEq for ReviewRow {
    fn eq(&self, other: &Self) -> bool {
        // The same site is the same row: comparing 30,000 of them reads no text.
        self.ticked == other.ticked
            && (Arc::ptr_eq(&self.at, &other.at) || self.at == other.at)
            && (Arc::ptr_eq(&self.row, &other.row) || self.row == other.row)
    }
}

/// The rows of the table, in tree order, from the tree's state.
pub(crate) fn review_rows(index: &TreeIndex, state: &TreeState) -> Vec<ReviewRow> {
    let mut at: Option<Arc<GroupAt>> = None;
    ordered_sites(index, state)
        .into_iter()
        .map(|(node, row)| {
            let here = match &at {
                Some(a) if a.node == node => a.clone(),
                _ => {
                    let made = Arc::new(GroupAt::of(index, &node));
                    at = Some(made.clone());
                    made
                }
            };
            ReviewRow {
                ticked: state.ticked.contains(&row.site_key),
                at: here,
                row,
            }
        })
        .collect()
}

/// Whether the cursor is on this row.
pub(crate) fn cursor_is_on(cursor: Option<&TreeRef>, r: &ReviewRow) -> bool {
    matches!(cursor, Some(TreeRef::Site { key, .. }) if *key == r.row.site_key)
}

/// The rows as the table was last given them. Two are equal when they are the same list.
#[derive(Clone, Debug)]
struct RowList(Rc<Vec<ReviewRow>>);

impl PartialEq for RowList {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// The last rows made and the state they were made from.
type MadeRows = Rc<RefCell<Option<(Rc<TreeIndex>, TreeState, RowList)>>>;

/// Whether `b` shows the rows `a` does: the same loaded lists, the same view, the same ticks. The
/// cursor, the open groups and a read that only started change no row.
fn same_rows(a: &TreeState, b: &TreeState) -> bool {
    a.view == b.view
        && a.ticked == b.ticked
        && a.loaded.len() == b.loaded.len()
        && a.loaded
            .iter()
            .zip(&b.loaded)
            .all(|((n, x), (m, y))| x.rows.same_list(&y.rows) && n == m)
}

/// [`review_rows`], made again only when the state shows other rows.
fn rows_once(made: &MadeRows, index: &Rc<TreeIndex>, state: &TreeState) -> RowList {
    if let Some((i, s, rows)) = made.borrow().as_ref() {
        if Rc::ptr_eq(i, index) && same_rows(s, state) {
            return rows.clone();
        }
    }
    let rows = RowList(Rc::new(review_rows(index, state)));
    *made.borrow_mut() = Some((index.clone(), state.clone(), rows.clone()));
    rows
}

/// What a cell asked for, for the table to hand to its callbacks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CellAction {
    /// Tick or untick an outlier.
    Tick(String),
    /// Open another row: its key, rule id and sub-group.
    GoTo(String, String, String),
}

/// The one place a cell leaves what it asked for (see the module docs).
static CELL_ACTION: GlobalSignal<Option<CellAction>> = Signal::global(|| None);

/// The class of a site row: the cursor, the severity and the marks the old table drew.
pub(crate) fn row_classes(r: &ReviewRow, focused: bool) -> String {
    let mut class = String::from("site-row");
    if r.row.severity == "critical" {
        class.push_str(" finding-row-critical");
    }
    if r.row
        .markers
        .contains(&camerata_api_types::review_view::Marker::Escalated)
    {
        class.push_str(" row-escalated");
    }
    if r.row.held.is_some() {
        class.push_str(" row-held");
    }
    if r.row.carried_by.is_some() {
        class.push_str(" row-carried");
    }
    if focused {
        class.push_str(" focused");
    }
    class
}

/// Takes a drag of the File:line or Headline handle from chorale (a column with no width would
/// start from 100px): the press is read here (before chorale sees it), the column's own width is
/// the start, and each move sends the column and its new width to the table. A double-click on the
/// handle (reset) is still chorale's.
const HEADLINE_DRAG_JS: &str = r#"
(function () {
  if (window.__camerataHeadlineDragOff) window.__camerataHeadlineDragOff();
  let drag = null;
  const down = (e) => {
    if (e.button !== 0 || !e.target || !e.target.closest) return;
    const th = e.target.closest('.review-table thead th');
    if (!th || e.target.style.cursor !== 'col-resize') return;
    const text = th.textContent.trim();
    const col = text.startsWith('Headline') ? 'headline' : text.startsWith('File:line') ? 'loc' : null;
    if (!col) return;
    e.preventDefault();
    e.stopPropagation();
    drag = { col, x: e.clientX, w: th.getBoundingClientRect().width };
  };
  const move = (e) => {
    if (drag) dioxus.send([drag.col, Math.max(40, drag.w + e.clientX - drag.x)]);
  };
  const up = () => { drag = null; };
  document.addEventListener('mousedown', down, true);
  document.addEventListener('mousemove', move, true);
  document.addEventListener('mouseup', up, true);
  window.__camerataHeadlineDragOff = () => {
    document.removeEventListener('mousedown', down, true);
    document.removeEventListener('mousemove', move, true);
    document.removeEventListener('mouseup', up, true);
  };
})();
"#;

/// The eight columns that have a width of their own (File:line and Headline have none).
const FIXED_WIDTHS: [(ColumnId, f64); 8] = [
    (COL_TICK, 24.0),
    (COL_MARKERS, 84.0),
    (COL_SEVERITY, 72.0),
    (COL_KIND, 90.0),
    (COL_S1, 66.0),
    (COL_S2, 66.0),
    (COL_DECISION, 74.0),
    (COL_ASK, 56.0),
];
/// The least File:line and Headline are ever drawn at: 67px each, which is what two columns with no
/// width get from the 666px minimum (equal shares of 134px); Headline's header needs 64.
const LOC_FLOOR: f64 = 67.0;
const HEADLINE_FLOOR: f64 = 67.0;

fn fixed_width(id: ColumnId) -> Option<f64> {
    FIXED_WIDTHS.iter().find(|(c, _)| *c == id).map(|(_, w)| *w)
}

/// The table's minimum width for the widths in use: each fixed column at its dragged width (else its
/// default), File:line and Headline at their dragged width when it is above their floor, else at the
/// floor. A box narrower than this scrolls the table sideways instead of squeezing a column that has
/// no width of its own under its floor. Reset widths gives 666.
pub(crate) fn review_min_width(dragged: &HashMap<ColumnId, f64>) -> f64 {
    let fixed: f64 = FIXED_WIDTHS
        .iter()
        .map(|(id, w)| dragged.get(id).copied().unwrap_or(*w))
        .sum();
    let flexible = |id: ColumnId, floor: f64| dragged.get(&id).copied().unwrap_or(0.0).max(floor);
    fixed + flexible(COL_LOC, LOC_FLOOR) + flexible(COL_HEADLINE, HEADLINE_FLOOR)
}

/// The columns: three hidden group columns (the node ids the table groups by) and the ten a
/// reviewer reads (#1137).
///
/// Eight columns have the width their content needs (a chip or a button shows whole, a header is
/// as wide as its label). File:line and Headline have none: the table is fixed-layout, so the two
/// share whatever the box has left equally (the file name shows whole at 1440 and wider; the path is
/// cut from the left). The table
/// is never narrower than the sum of those (the `min-width` of `.review-table table` in the stylesheet): a narrower box scrolls the table
/// sideways inside itself instead of clipping a column or painting under the pane. A width the
/// reviewer drags still wins (it is saved by chorale under `WIDTHS_KEY`).
pub(crate) fn review_columns() -> Vec<ColumnDef<ReviewRow>> {
    let text = |id: ColumnId, label: &str, width: Option<f64>, f: fn(&ReviewRow) -> String| {
        let col = ColumnDef::new(id, label, move |r: &ReviewRow| CellValue::Text(f(r)));
        match width {
            Some(px) => col.initial_width(px),
            None => col,
        }
    };
    vec![
        text(COL_CATEGORY, "Category", Some(10.0), |r| {
            r.at.path[0].clone()
        }),
        text(COL_RULE, "Rule", Some(10.0), |r| r.at.path[1].clone()),
        text(COL_GROUP, "Group", Some(10.0), |r| r.at.path[2].clone()),
        text(COL_TICK, "", fixed_width(COL_TICK), |r| {
            r.ticked.to_string()
        }),
        text(COL_MARKERS, "Markers", fixed_width(COL_MARKERS), |r| {
            marker_cell(&r.row).fold_label().unwrap_or_default()
        }),
        text(COL_SEVERITY, "Severity", fixed_width(COL_SEVERITY), |r| {
            r.row.severity.clone()
        }),
        text(COL_KIND, "Kind", fixed_width(COL_KIND), |r| {
            kind_tag_of(&r.row).to_string()
        }),
        text(COL_LOC, "File:line", None, |r| file_line(&r.row)),
        text(COL_HEADLINE, "Headline", None, |r| r.row.headline.clone()),
        text(COL_S1, "Stage 1", fixed_width(COL_S1), |r| {
            stage1_cell(&r.row)
        }),
        text(COL_S2, "Stage 2", fixed_width(COL_S2), |r| {
            stage2_cell(&r.row)
        }),
        text(COL_DECISION, "Decision", fixed_width(COL_DECISION), |r| {
            decision_cell(&r.row).label
        }),
        text(COL_ASK, "Ask", fixed_width(COL_ASK), |_| String::new()),
    ]
}

/// The full text of a cell, for its hover (a cell clips what does not fit its column).
fn cell_title(r: &ReviewRow, class: &str) -> String {
    match class {
        "col-dec" => {
            let d = decision_cell(&r.row);
            match d.note {
                Some(note) => format!("{} ({note})", d.label),
                None => d.label,
            }
        }
        "col-loc" => format!("{} ({})", file_line(&r.row), r.row.repo),
        "col-headline" => r.row.headline.clone(),
        "col-kind" => kind_chip_parts(kind_tag_of(&r.row)).2.to_string(),
        "col-s1" => format!("{} ({})", stage1_cell(&r.row), r.row.stage1.reason),
        "col-s2" => r
            .row
            .stage2
            .as_ref()
            .map(|s| format!("{} ({})", stage2_cell(&r.row), s.why))
            .unwrap_or_default(),
        "col-sev" => severity_label(&r.row.severity).to_string(),
        "col-markers" => r
            .row
            .markers
            .iter()
            .map(|m| format!("{m:?}"))
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

/// The cells that draw more than text.
pub(crate) fn review_renderers() -> RowCellRenderers<ReviewRow> {
    let mut m: HashMap<ColumnId, RowCellRenderer<ReviewRow>> = HashMap::new();
    // Every cell is wrapped in a span with the class the old table gave its column (`col-dec`,
    // `col-loc`...), so the stylesheet and the click-throughs keep finding it.
    let mut put = |id: ColumnId, class: &'static str, f: fn(&ReviewRow) -> Element| {
        m.insert(
            id,
            Arc::new(move |r: &ReviewRow, _v: &CellValue| {
                let tip = cell_title(r, class);
                rsx! { span { class: "{class}", title: "{tip}", {f(r)} } }
            }) as RowCellRenderer<ReviewRow>,
        );
    };
    put(COL_TICK, "col-tick", tick_cell);
    put(COL_MARKERS, "col-markers", markers_cell);
    put(COL_SEVERITY, "col-sev", |r| {
        rsx! {
            span { class: "tree-badge tree-badge-{severity_badge(&r.row.severity)}",
                "{severity_label(&r.row.severity)}"
            }
        }
    });
    put(COL_KIND, "col-kind", |r| {
        let (class, label, tip) = kind_chip_parts(kind_tag_of(&r.row));
        rsx! { span { class: "{class}", title: "{tip}", "{label}" } }
    });
    put(COL_LOC, "col-loc", |r| {
        let token = dom_token(&r.row.site_key);
        let node = dom_token(&r.at.node);
        rsx! {
            span {
                id: "site-{token}",
                class: "site-loc",
                "data-site": "{token}",
                "data-node": "{node}",
                title: "{file_line(&r.row)} ({r.row.repo})",
                "{file_line(&r.row)}"
            }
        }
    });
    put(COL_HEADLINE, "col-headline", headline_cell);
    put(COL_S1, "col-s1", |r| {
        rsx! { span { title: "{r.row.stage1.reason}", "{stage1_cell(&r.row)}" } }
    });
    put(COL_S2, "col-s2", |r| {
        let why = r
            .row
            .stage2
            .as_ref()
            .map(|s| s.why.clone())
            .unwrap_or_default();
        rsx! { span { title: "{why}", "{stage2_cell(&r.row)}" } }
    });
    put(COL_DECISION, "col-dec", decision_cell_view);
    put(COL_ASK, "col-ask", |r| {
        let target = crate::cockpit::ask::AskTarget::of_site(&r.row);
        rsx! { span { onclick: move |e| e.stop_propagation(), crate::cockpit::ask::AskButton { target } } }
    });
    RowCellRenderers::new(m)
}

fn tick_cell(r: &ReviewRow) -> Element {
    if !is_outlier(&r.row) {
        return rsx! {};
    }
    let key = r.row.site_key.clone();
    rsx! {
        input {
            r#type: "checkbox",
            checked: r.ticked,
            title: "Include this outlier in the next batch decision",
            "aria-label": "Include this outlier in the next batch decision",
            onclick: move |e| e.stop_propagation(),
            onchange: move |_| *CELL_ACTION.write() = Some(CellAction::Tick(key.clone())),
        }
    }
}

fn markers_cell(r: &ReviewRow) -> Element {
    let cell = marker_cell(&r.row);
    let also = camerata_ui_core::tree::place::also_match_chip(&r.row);
    let fold = cell.fold_label();
    let fold_tip = cell.fold_tip();
    rsx! {
        span { class: "mark-cell",
            for chip in cell.shown.iter() {
                span { key: "{chip.class}", class: "{chip.class}", title: "{chip.tip}", "{chip.label}" }
            }
            if let Some(fold) = fold {
                span { class: "mark-fold", title: "{fold_tip}", "{fold}" }
            }
            if let Some(chip) = also {
                span { class: "{chip.class}", title: "{chip.tip}", "{chip.label}" }
            }
        }
    }
}

fn headline_cell(r: &ReviewRow) -> Element {
    let pointer = camerata_ui_core::tree::place::carried_pointer(&r.row);
    let carrier = r.row.carried_by.clone();
    rsx! {
        span { class: "site-headline", title: "{r.row.headline}",
            if let (Some(text), Some(by)) = (pointer, carrier) {
                a {
                    class: "carried-pointer",
                    href: "#",
                    title: "Open the row that carries this rule",
                    onclick: move |e| {
                        e.prevent_default();
                        e.stop_propagation();
                        *CELL_ACTION.write() = Some(CellAction::GoTo(
                            by.site_key.clone(),
                            by.rule_id.clone(),
                            by.node_id.clone(),
                        ));
                    },
                    "{text}"
                }
            } else {
                "{r.row.headline}"
            }
        }
    }
}

/// What makes a table row the same row from one read to the next. A place several rules cover
/// is one site key under each of those rules' sub-groups, so the key alone names more than one
/// row; the sub-group is part of the name.
/// The table's id of each row, kept for as long as the lane is: a row that leaves the view and comes
/// back, or is read again, is the same row to the table. By sub-group, then by site key.
#[derive(Default)]
struct RowIds(HashMap<String, HashMap<String, RowId>>);

impl RowIds {
    /// `rows` with their ids, in order.
    fn with_ids(&mut self, rows: &[ReviewRow]) -> Vec<(RowId, ReviewRow)> {
        let mut out = Vec::with_capacity(rows.len());
        for chunk in rows.chunk_by(|a, b| Arc::ptr_eq(&a.at, &b.at)) {
            let node = &chunk[0].at.node;
            if !self.0.contains_key(node) {
                self.0.insert(node.clone(), HashMap::new());
            }
            let Some(ids) = self.0.get_mut(node) else {
                continue;
            };
            for r in chunk {
                let id = match ids.get(&r.row.site_key) {
                    Some(id) => *id,
                    None => {
                        let id = RowId::new();
                        ids.insert(r.row.site_key.clone(), id);
                        id
                    }
                };
                out.push((id, r.clone()));
            }
        }
        out
    }
}

fn decision_cell_view(r: &ReviewRow) -> Element {
    let decision = decision_cell(&r.row);
    let merged = camerata_ui_core::edits::merged_into_jump(&r.row);
    rsx! {
        // A merged row's "Merged into path:line" is a jump to the row it was merged into.
        if let Some((key, rule, node)) = merged {
            a {
                class: "dec-decided merged-pointer",
                href: "#",
                title: "{decision.label}. Open the row this one was merged into.",
                onclick: move |e| {
                    e.prevent_default();
                    e.stop_propagation();
                    *CELL_ACTION.write() = Some(CellAction::GoTo(key.clone(), rule.clone(), node.clone()));
                },
                "{decision.label}"
            }
        } else {
            span {
                class: match decision.tone {
                    DecisionTone::Decided => "dec-decided",
                    DecisionTone::Unresolved => "dec-unresolved",
                },
                "{decision.label}"
            }
        }
        if decision.inherited {
            span { class: "dec-inherited", "inherited" }
        }
        if let Some(note) = decision.note.clone() {
            span { class: "dec-carried-note", "{note}" }
        }
    }
}

/// The key chorale gives the group of `node`: the ids of the groups above it and its own.
fn group_key_of(index: &TreeIndex, node: &str) -> GroupKey {
    let path = group_path(index, node);
    let depth = index.path_to(node).len().clamp(1, 3);
    GroupKey::from_values(&path[3 - depth..])
}

/// The nodes that have at least one row in the table (a group without rows has no header), each
/// with the key the table knows it by.
fn nodes_with_rows(index: &TreeIndex, rows: &[ReviewRow]) -> BTreeMap<String, GroupKey> {
    let mut out = BTreeMap::new();
    for chunk in rows.chunk_by(|a, b| Arc::ptr_eq(&a.at, &b.at)) {
        for id in index.path_to(&chunk[0].at.node) {
            if let Entry::Vacant(new) = out.entry(id) {
                let key = group_key_of(index, new.key());
                new.insert(key);
            }
        }
    }
    out
}

/// The line of the table the cursor is on, if the table has it.
fn cursor_line<'a>(
    cursor: &TreeRef,
    nodes: &'a BTreeMap<String, GroupKey>,
    rows: &[(RowId, ReviewRow)],
) -> Option<Line<'a>> {
    match cursor {
        TreeRef::Node(id) => nodes.get(id).map(Line::Group),
        TreeRef::Site { node, key } => rows
            .iter()
            .find(|(_, r)| r.row.site_key == *key && r.at.node == *node)
            .map(|(id, _)| Line::Row(*id)),
    }
}

/// The open set of the table, over `nodes`.
fn table_open(
    nodes: &BTreeMap<String, GroupKey>,
    collapsed: &HashSet<GroupKey>,
) -> BTreeSet<String> {
    nodes
        .iter()
        .filter(|(_, key)| !collapsed.contains(key))
        .map(|(n, _)| n.clone())
        .collect()
}

/// What a group header needs to know of its sub-group's reading, without the rows (a header is
/// drawn for each of thousands of groups; the rows are the table's).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupLoad {
    pub read: usize,
    pub load: Load,
}

impl From<&LoadedSites> for GroupLoad {
    fn from(l: &LoadedSites) -> Self {
        Self {
            read: l.rows.len(),
            load: l.load.clone(),
        }
    }
}

/// The content of one group header, on one line (the chevron is chorale's).
#[component]
fn GroupHeaderLine(
    node: TreeNodeView,
    focused: bool,
    loaded: Option<GroupLoad>,
    on_focus: Callback<String>,
    on_retry: Callback<String>,
) -> Element {
    let token = dom_token(&node.id);
    let terms = count_terms(&node.counts);
    let decided = is_fully_decided(&node.counts);
    let class = match (focused, node.thrown_out) {
        (true, true) => "tree-node focused thrown-out",
        (true, false) => "tree-node focused",
        (false, true) => "tree-node thrown-out",
        (false, false) => "tree-node",
    };
    let flags = node.flags.join("\n");
    let n_flags = node.flags.len();
    let id = node.id.clone();
    let failed = loaded.as_ref().and_then(|l| match &l.load {
        Load::Failed(m) => Some(m.clone()),
        _ => None,
    });
    let loading = loaded
        .as_ref()
        .is_some_and(|l| l.read == 0 && l.load == Load::Loading);
    let id_retry = node.id.clone();
    rsx! {
        div {
            class: "{class}",
            id: "tree-node-{token}",
            "data-node": "{token}",
            onclick: move |_| on_focus.call(id.clone()),
            if decided {
                span { class: "tree-check", title: "Every site here is decided", "\u{2713}" }
            }
            span { class: "tree-label", title: "{node.label}", "{node.label}" }
            if n_flags > 0 {
                span { class: "tree-flag", title: "{flags}",
                    if n_flags == 1 { "1 flag" } else { "{n_flags} flags" }
                }
            }
            span { class: "tree-counts",
                for (i, term) in terms.into_iter().enumerate() {
                    span {
                        key: "{i}",
                        class: match term.tone {
                            CountTone::Plain => "",
                            CountTone::Amber => "count-amber",
                            CountTone::Orange => "count-orange",
                            CountTone::Red => "count-red",
                        },
                        if i > 0 { "\u{b7} " }
                        "{term.text}"
                    }
                }
            }
            if loading {
                span { class: "sites-loading", "Loading sites" }
            }
            if let Some(message) = failed {
                span { class: "sites-error", title: "{message}",
                    "Could not read the sites "
                    button {
                        class: "btn-edit-sm",
                        onclick: move |e| {
                            e.stop_propagation();
                            on_retry.call(id_retry.clone());
                        },
                        "Retry"
                    }
                }
            }
        }
    }
}

/// The review table. Props only: it draws `state` and reports what the reviewer does.
#[component]
pub(crate) fn ReviewTable(
    index: Rc<TreeIndex>,
    state: TreeState,
    #[props(default)] on_toggle: Callback<String>,
    #[props(default)] on_focus_node: Callback<String>,
    #[props(default)] on_focus_site: Callback<(String, String)>,
    #[props(default)] on_tick: Callback<String>,
    #[props(default)] on_goto: Callback<(String, String, String)>,
    #[props(default)] on_retry: Callback<String>,
    #[props(default)] on_view: Callback<ViewState>,
    #[props(default)] on_retry_feed: Callback<()>,
    /// The reviewer picked another order (#1588). The table is mounted again for it (its key).
    #[props(default)]
    on_order: Callback<ReviewOrder>,
    /// Export CSV of the rows shown (#1588).
    #[props(default)]
    on_export: Callback<()>,
    /// Export CSV was pressed while findings were still loading: it waits for the rest (#1587).
    #[props(default)]
    export_waiting: bool,
    /// How high the box the table scrolls in is, in pixels. A gallery page is a still picture that
    /// nobody can scroll, so it may give the table the room its rows need.
    #[props(default = TABLE_HEIGHT)]
    table_height: f64,
) -> Element {
    let made: MadeRows = use_hook(Rc::default);
    let rows = rows_once(&made, &index, &state);
    // Laid out once, when the table mounts: the caller mounts another table for another order.
    let order = use_hook(|| state.order);
    let status = camerata_ui_core::tree::table::feed_status(&index, &state);
    // The rows the table starts with are made once; later reads reach it through the effect below.
    let row_ids: Rc<RefCell<RowIds>> = use_hook(Rc::default);
    let initial: Rc<Vec<(RowId, ReviewRow)>> =
        use_hook(|| Rc::new(row_ids.borrow_mut().with_ids(&rows.0)));
    let handle = super::super::use_table({
        let initial = initial.clone();
        move || {
            let mut table = TableState::new(initial.as_ref().clone(), review_columns());
            // Rows read before the table mounts are all in one view; later reads grow it (below).
            table.page_size = super::super::table::page_size_for(initial.len());
            table.buffer_rows = review_window::BUFFER_LINES;
            table.viewport_height = table_height;
            // The three group columns hold the node ids the table groups by; they are not read.
            for col in [COL_CATEGORY, COL_RULE, COL_GROUP] {
                table.column_visibility.insert(col, false);
            }
            table
        }
    });
    // File:line and Headline have no default width (they share what the others leave), so chorale
    // would start a drag of their handles from 100px and the column would first shrink. The drag is
    // read here from the width the column has.
    use_hook(move || {
        spawn(async move {
            let mut drag = dioxus::document::eval(HEADLINE_DRAG_JS);
            while let Ok((col, width)) = drag.recv::<(String, f64)>().await {
                let col = if col == "loc" { COL_LOC } else { COL_HEADLINE };
                let _ = handle.set_column_width(col, width);
            }
        });
    });
    // The table's minimum follows the widths in use (a dragged column counts at its dragged width).
    // A memo: the body re-runs only when the minimum itself changes, not on every state write (a
    // scroll tick, a cursor move).
    let min_width = use_memo(move || review_min_width(&handle.signal().read().column_widths));
    #[cfg(test)]
    TEST_HANDLE.with(|h| *h.borrow_mut() = Some(handle));
    let mut agreed = use_signal(|| Option::<BTreeSet<String>>::None);
    // The line under the pointer, and the scroll a change of the lines asks for (below).
    let pointer = use_hook(|| Rc::new(Cell::new(None::<usize>)));
    use_hook({
        let pointer = pointer.clone();
        move || {
            spawn(async move {
                let mut over = dioxus::document::eval(review_window::POINTER_JS);
                while let Ok(line) = over.recv::<i64>().await {
                    pointer.set(usize::try_from(line).ok());
                }
            });
        }
    });
    let mut scroll_by = use_signal(|| (0_u64, 0.0_f64));
    use_effect(move || {
        let (_, px) = scroll_by();
        if px.abs() > 0.5 {
            dioxus::document::eval(&review_window::scroll_by_js(px));
        }
    });

    // Keep the table's rows the tree's rows and bring the open sets together, in one write that
    // leaves what the reviewer is on where it is (`review_window::rewrite`).
    // The table's own open groups, so a click on a group's arrow reaches the tree (it opens the
    // sub-group, reads a stale one again) and not only the table.
    let table_collapsed = use_memo(move || handle.signal().read().collapsed_groups.clone());
    {
        let index_fx = index.clone();
        let open = state.open.clone();
        let cursor = state.cursor.clone();
        let row_ids = row_ids.clone();
        // The rows the table was given last, and the nodes they sit in.
        let given = use_hook(|| {
            Rc::new(RefCell::new((
                rows.clone(),
                Rc::new(nodes_with_rows(&index, &rows.0)),
            )))
        });
        use_effect(use_reactive((&rows, &open), move |(rows, open)| {
            let _ = table_collapsed.read();
            let (had, had_nodes) = given.borrow().clone();
            let rows_changed = had != rows;
            let nodes = if rows_changed {
                Rc::new(nodes_with_rows(&index_fx, &rows.0))
            } else {
                had_nodes
            };
            let structure_changed =
                rows_changed
                    && (had.0.len() != rows.0.len()
                        || had.0.iter().zip(rows.0.iter()).any(|(a, b)| {
                            a.row.site_key != b.row.site_key || a.at.node != b.at.node
                        }));
            if rows_changed {
                *given.borrow_mut() = (rows.clone(), nodes.clone());
            }
            let next_rows = rows_changed.then(|| row_ids.borrow_mut().with_ids(&rows.0));

            // The flat table has no groups to open: the tree's open set is left as it is, so
            // Category first shows the same groups open as before.
            let mut next_collapsed = None;
            if order.grouped() {
                let collapsed = handle.signal().peek().collapsed_groups.clone();
                let tree_open: BTreeSet<String> = open
                    .iter()
                    .filter(|n| nodes.contains_key(*n))
                    .cloned()
                    .collect();
                let table_now = table_open(&nodes, &collapsed);
                let known = agreed.peek().clone();
                // The first time, and whenever the rows changed under the groups, the table is
                // made to say what the tree says.
                let base = if structure_changed { None } else { known };
                let agreed_now = if let Some(base) = base {
                    let sync = open_sync(&tree_open, &table_now, &base);
                    if !sync.to_table.is_empty() {
                        let mut next = collapsed;
                        for (node, open_now) in &sync.to_table {
                            if let Some(key) = nodes.get(node) {
                                if *open_now {
                                    next.remove(key);
                                } else {
                                    next.insert(key.clone());
                                }
                            }
                        }
                        next_collapsed = Some(next);
                    }
                    for (node, open_now) in &sync.to_state {
                        if open.contains(node) != *open_now {
                            on_toggle.call(node.clone());
                        }
                    }
                    sync.agreed
                } else {
                    let next: HashSet<GroupKey> = nodes
                        .iter()
                        .filter(|(n, _)| !tree_open.contains(*n))
                        .map(|(_, key)| key.clone())
                        .collect();
                    if next != collapsed {
                        next_collapsed = Some(next);
                    }
                    tree_open
                };
                if agreed.peek().as_ref() != Some(&agreed_now) {
                    agreed.set(Some(agreed_now));
                }
            }
            if next_rows.is_none() && next_collapsed.is_none() {
                return;
            }
            let written = {
                let mut sig = handle.signal();
                let written = {
                    let table = sig.peek();
                    let on = cursor
                        .as_ref()
                        .and_then(|c| cursor_line(c, &nodes, &table.rows));
                    review_window::rewrite(
                        &table,
                        next_rows,
                        next_collapsed,
                        Hold {
                            pointer: pointer.get(),
                            cursor: on,
                        },
                    )
                };
                sig.set(written.table);
                (written.scroll_by, written.pointer)
            };
            pointer.set(written.1);
            if written.0.abs() > 0.5 {
                let turn = scroll_by.peek().0 + 1;
                scroll_by.set((turn, written.0));
            }
        }));
    }
    // The cursor's line can be one the table does not draw (a key held down, a jump, a door): the
    // table scrolls to it, and the lane's own `follow_selected` does the last step.
    {
        let index_fx = index.clone();
        let rows_fx = rows.clone();
        use_effect(use_reactive(&state.cursor, move |cursor| {
            let Some(cursor) = cursor else { return };
            let top = {
                let sig = handle.signal();
                let table = sig.peek();
                let nodes = match &cursor {
                    TreeRef::Node(_) => nodes_with_rows(&index_fx, &rows_fx.0),
                    TreeRef::Site { .. } => BTreeMap::new(),
                };
                let top = cursor_line(&cursor, &nodes, &table.rows)
                    .and_then(|line| review_window::scroll_to_draw(&table, line));
                top
            };
            if let Some(top) = top {
                handle.set_scroll(top);
                dioxus::document::eval(&review_window::scroll_to_js(top));
            }
        }));
    }

    // The cells' own doors: a tick, a jump.
    use_effect(move || {
        let action = CELL_ACTION.read().clone();
        if let Some(action) = action {
            *CELL_ACTION.write() = None;
            match action {
                CellAction::Tick(key) => on_tick.call(key),
                CellAction::GoTo(k, r, n) => on_goto.call((k, r, n)),
            }
        }
    });

    // A click on a row puts the cursor on it.
    let on_row_click = Callback::new(move |id: RowId| {
        // Looked up when the click comes, not when the page drew: rows are added to the table
        // after the draw (a page read, a tab changed back) and a map kept from the draw would
        // not know them.
        let found = handle
            .signal()
            .peek()
            .rows
            .iter()
            .find(|(rid, _)| *rid == id)
            .map(|(_, r)| (r.at.node.clone(), r.row.site_key.clone()));
        if let Some(found) = found {
            on_focus_site.call(found);
        }
    });

    let header = {
        let index = index.clone();
        let cursor = state.cursor.clone();
        let loads: Rc<HashMap<String, GroupLoad>> = Rc::new(
            state
                .loaded
                .iter()
                .map(|(k, l)| (k.clone(), GroupLoad::from(l)))
                .collect(),
        );
        Callback::new(move |ctx: GroupHeaderContext| -> Element {
            let Some(node) = index.node(&ctx.label).cloned() else {
                return rsx! { span { "{ctx.label}" } };
            };
            let focused = cursor == Some(TreeRef::Node(node.id.clone()));
            let loaded = loads.get(&node.id).cloned();
            rsx! {
                GroupHeaderLine { node, focused, loaded, on_focus: on_focus_node, on_retry }
            }
        })
    };

    // Mounted with the tree's open groups open (the table collapses everything on mount).
    let open_groups: Vec<GroupKey> = use_hook(|| {
        if !order.grouped() {
            return Vec::new();
        }
        nodes_with_rows(&index, &rows.0)
            .into_iter()
            .filter(|(n, _)| state.open.contains(n))
            .map(|(_, key)| key)
            .collect()
    });
    let row_class = {
        let cursor = state.cursor.clone();
        RowClass::new(move |r: &ReviewRow| Some(row_classes(r, cursor_is_on(cursor.as_ref(), r))))
    };
    let whole = status.whole();
    rsx! {
        // Always here and always one line high, so the table does not move when the loading ends.
        div { class: "review-feed", role: "status",
            if status.loading {
                span { class: "review-feed-progress", "data-control": "review-feed-progress", "{status.count_line()}" }
            } else {
                span { class: "review-feed-count", "data-control": "review-feed-count", "{status.count_line()}" }
            }
            if let Some(line) = status.failure_line() {
                span { class: "review-feed-failed", "data-control": "review-feed-failed", "{line}" }
                button {
                    class: "btn-edit-sm review-feed-retry",
                    "data-control": "review-feed-retry",
                    onclick: move |_| on_retry_feed.call(()),
                    "Retry"
                }
                if let Some(note) = status.failure_note() {
                    span { class: "review-feed-note", "{note}" }
                }
            }
        }
        ReviewToolbar {
            order,
            on_order,
            on_export,
            view: state.view.clone(),
            shown: rows.0.len(),
            loaded: status.sites_read,
            whole,
            export_waiting,
            on_view,
        }
        div { class: "review-table", style: "--review-min-width: {min_width}px",
            CamerataTable::<ReviewRow> {
                handle,
                open_groups,
                sort_enabled: false,
                resize_enabled: true,
                group_by: if order.grouped() { vec![COL_CATEGORY, COL_RULE, COL_GROUP] } else { Vec::new() },
                load_all: true,
                virtualized: true,
                row_cell_renderers: review_renderers(),
                row_class,
                on_row_click,
                group_header_renderer: header,
                widths_key: WIDTHS_KEY.to_string(),
            }
        }
    }
}

/// The state tabs, the chips and the search box above the table (#1137).
#[component]
fn ReviewToolbar(
    order: ReviewOrder,
    on_order: Callback<ReviewOrder>,
    on_export: Callback<()>,
    view: ViewState,
    shown: usize,
    loaded: usize,
    /// Every finding is loaded: the counts are the inspection's own.
    whole: bool,
    export_waiting: bool,
    on_view: Callback<ViewState>,
) -> Element {
    let narrowed = !view.is_default();
    let v_search = view.clone();
    rsx! {
        div {
            class: "review-toolbar",
            // The toolbar's own keydown does not rise to the lane's handler. The letters and
            // arrows still reach the cursor row on purpose (click a tab, then work down it with
            // the keys): the region's capture listener sends them there, and keeps only Enter and
            // Space for the button that has the focus.
            onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
            div { class: "review-tabs", role: "tablist",
                for tab in StateTab::ALL {
                    button {
                        key: "{tab.slug()}",
                        class: if view.tab == tab { "review-tab active" } else { "review-tab" },
                        role: "tab",
                        "aria-selected": "{view.tab == tab}",
                        "data-tab": "{tab.slug()}",
                        onclick: {
                            let view = view.clone();
                            move |_| on_view.call(ViewState { tab, ..view.clone() })
                        },
                        "{tab.label()}"
                    }
                }
            }
            div { class: "review-chips",
                for chip in Chip::ALL {
                    button {
                        key: "{chip.slug()}",
                        class: if view.chips.contains(&chip) { "review-chip active" } else { "review-chip" },
                        "aria-pressed": "{view.chips.contains(&chip)}",
                        "data-chip": "{chip.slug()}",
                        onclick: {
                            let view = view.clone();
                            move |_| {
                                let mut next = view.clone();
                                if !next.chips.remove(&chip) {
                                    next.chips.insert(chip);
                                }
                                on_view.call(next);
                            }
                        },
                        "{chip.label()}"
                    }
                }
            }
            input {
                class: "review-search",
                r#type: "search",
                placeholder: "Search rule, file or text",
                "aria-label": "Search the review table",
                // Typing is the search's: the tree's letter keys and `1` to `5` must not see it.
                onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
                value: "{view.query}",
                oninput: move |e| on_view.call(ViewState { query: e.value(), ..v_search.clone() }),
            }
            label { class: "review-order", title: "{order.tip()}",
                "Order "
                select {
                    "data-control": "review-order",
                    "aria-label": "Order of the table",
                    onchange: move |e| {
                        if let Some(next) = ReviewOrder::from_slug(&e.value()) {
                            if next != order {
                                on_order.call(next);
                            }
                        }
                    },
                    for o in ReviewOrder::ALL {
                        option {
                            key: "{o.slug()}",
                            value: "{o.slug()}",
                            selected: o == order,
                            title: "{o.tip()}",
                            "{o.label()}"
                        }
                    }
                }
            }
            button {
                class: "btn-edit-sm review-export",
                "data-control": "review-export-csv",
                title: "Save the rows shown, in the order shown, as a CSV file (closed groups included)",
                disabled: export_waiting,
                onclick: move |_| on_export.call(()),
                if export_waiting { "{LOADING_FIRST}" } else { "Export CSV" }
            }
            span { class: "review-shown", "data-control": "review-shown",
                "{thousands(shown)} of {thousands(loaded)} rows shown"
                if !whole { " so far" }
            }
            if narrowed {
                button {
                    class: "btn-edit-sm review-clear",
                    "data-control": "review-clear",
                    title: "Show every row again",
                    onclick: move |_| on_view.call(ViewState::default()),
                    "Clear filters"
                }
            }
        }
    }
}

#[cfg(test)]
mod min_width_tests {
    use super::*;

    #[test]
    fn the_minimum_follows_the_widths_in_use_and_resets_to_666() {
        let none = HashMap::new();
        assert_eq!(review_min_width(&none), 666.0, "the default minimum");
        let kind = HashMap::from([(COL_KIND, 340.0)]);
        assert_eq!(
            review_min_width(&kind),
            666.0 + 250.0,
            "Kind +250 counts whole"
        );
        let loc = HashMap::from([(COL_LOC, 300.0)]);
        assert_eq!(review_min_width(&loc), 666.0 - 67.0 + 300.0);
        let small = HashMap::from([(COL_LOC, 40.0), (COL_HEADLINE, 40.0)]);
        assert_eq!(
            review_min_width(&small),
            666.0,
            "a flexible column never counts below its floor"
        );
    }
}
