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

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use crate::cockpit::long_text::RuleWords;
use camerata_api_types::review_view::{SiteRow, TreeNodeView};
use camerata_ui_core::tree::facets::{facets, Facets};
use camerata_ui_core::tree::loaded::Kept;
use camerata_ui_core::tree::order::ReviewOrder;
use camerata_ui_core::tree::state::{Load, LoadedSites, TreeIndex, TreeRef, TreeState};
use camerata_ui_core::tree::table::{group_path, open_sync, ordered_sites};
use camerata_ui_core::tree::views::{area_choices, AreaChoice, Chip, StateTab, ViewState};
use camerata_ui_core::tree::{
    count_terms, decision_cell, dom_token, file_line, is_fully_decided, is_outlier, kind_tag_of,
    marker_cell, severity_badge, severity_label, stage1_cell, stage2_cell, thousands, CountTone,
    DecisionTone,
};
use chorale_core::GroupKey;
use chorale_dioxus::GroupHeaderContext;
use dioxus::prelude::*;

use super::super::one_table::{EngineChip, ENGINE_CHIP, HELD_SWITCH};
use super::super::scan::kind_chip_parts;
use super::super::table::{CamerataTable, NOTHING_HERE, NO_MATCH};
use super::super::{CellValue, ColumnDef, ColumnId, RowCellRenderer, RowCellRenderers, RowClass};
use super::super::{RowId, TableState};
use super::table_scroll::{self, Place};
use super::FOCUSED_ROW_SELECTOR;

#[cfg(test)]
thread_local! {
    /// The table's handle, for a test that reads its state after the effects ran.
    pub(crate) static TEST_HANDLE: std::cell::RefCell<Option<chorale_dioxus::UseTableHandle<ReviewRow>>> =
        const { std::cell::RefCell::new(None) };
}

/// The name of this table's view for the saved column widths.
pub(crate) const WIDTHS_KEY: &str = "review";

const COL_CATEGORY: ColumnId = ColumnId("category");
const COL_RULE: ColumnId = ColumnId("rule");
const COL_GROUP: ColumnId = ColumnId("group");
/// The rule a row breaks: a column of the orders with no group rows (#1624). Under group rows the
/// rule is the group's name.
const COL_RULE_ID: ColumnId = ColumnId("rule-id");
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

/// The `data-control` mark of a row whose decision waits for the server.
pub(crate) const NOT_STORED: &str = "decision-not-stored";
/// What it means, on the row's hover and in the side pane: `refused` is the server's reason when it
/// answered and said no. That one is not sent again by itself. `undo`: what waits is an undo, so
/// the row reads as undecided while the store still has a decision on it.
pub(crate) fn not_stored_line(refused: Option<&str>, undo: bool) -> String {
    match refused {
        Some(why) if undo => camerata_ui_core::decisions::undo_refused(why),
        None => "Not stored yet. The server has not taken this yet. Camerata sends it again every \
                 few seconds. Keep the app open."
            .to_string(),
        Some(why) => format!(
            "Not stored. The server refused it: {}. It is not in an export until it is stored. \
             Decide the row again to send it again.",
            why.trim_end_matches('.')
        ),
    }
}

/// One row of the table: a site, the sub-group it was read under, and what the screen needs to
/// know about it that is not on the site (is it ticked, is the cursor on it).
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct ReviewRow {
    pub node: String,
    pub path: [String; 3],
    pub row: Arc<SiteRow>,
    pub ticked: bool,
    pub focused: bool,
    /// The server has not taken the row's last decision, or its undo, yet.
    pub waiting: Option<Option<String>>,
}

/// The rows of the table, in tree order, from the tree's state. The marked one is the row in hand
/// ([`TreeState::in_hand`]), in its own group: a place two rules cover is a row of both.
pub(crate) fn review_rows(index: &TreeIndex, state: &TreeState) -> Vec<ReviewRow> {
    let in_hand = state.row_in_hand(index);
    ordered_sites(index, state)
        .into_iter()
        .map(|(node, row)| ReviewRow {
            path: group_path(index, &node),
            focused: in_hand
                .as_ref()
                .is_some_and(|(at, key)| *at == node && *key == row.site_key),
            ticked: state.ticked.contains(&row.site_key),
            waiting: state.waiting.get(&row.site_key).cloned(),
            node,
            row,
        })
        .collect()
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
pub(crate) fn row_classes(r: &ReviewRow) -> String {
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
    if r.focused {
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
/// The width of the rule column: a long id shows its start, and the whole id on hover.
const RULE_ID_WIDTH: f64 = 128.0;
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
///
/// An order with no group rows has the rule column too, and its width counts.
pub(crate) fn review_min_width(dragged: &HashMap<ColumnId, f64>, grouped: bool) -> f64 {
    let rule = (!grouped).then_some((COL_RULE_ID, RULE_ID_WIDTH));
    let fixed: f64 = FIXED_WIDTHS
        .iter()
        .chain(rule.iter())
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
///
/// An order with no group rows (`grouped` is false) has one more: the rule, which no group row
/// names there.
pub(crate) fn review_columns(grouped: bool) -> Vec<ColumnDef<ReviewRow>> {
    let text = |id: ColumnId, label: &str, width: Option<f64>, f: fn(&ReviewRow) -> String| {
        let col = ColumnDef::new(id, label, move |r: &ReviewRow| CellValue::Text(f(r)));
        match width {
            Some(px) => col.initial_width(px),
            None => col,
        }
    };
    let mut columns = vec![
        text(COL_CATEGORY, "Category", Some(10.0), |r| r.path[0].clone()),
        text(COL_RULE, "Rule", Some(10.0), |r| r.path[1].clone()),
        text(COL_GROUP, "Group", Some(10.0), |r| r.path[2].clone()),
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
    ];
    if !grouped {
        let before_place = columns
            .iter()
            .position(|c| c.id == COL_LOC)
            .unwrap_or(columns.len());
        columns.insert(
            before_place,
            text(COL_RULE_ID, "Rule", Some(RULE_ID_WIDTH), |r| {
                r.row.rule_id.clone()
            }),
        );
    }
    columns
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
        "col-rule" => r.row.rule_id.clone(),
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
        rsx! { span { class: "{class}", title: "{label}: {tip}", "{label}" } }
    });
    put(COL_RULE_ID, "col-rule", |r| rsx! { "{r.row.rule_id}" });
    put(COL_LOC, "col-loc", |r| {
        let token = dom_token(&r.row.site_key);
        let node = dom_token(&r.node);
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
        let hover = camerata_ui_core::long_text::for_hover(&r.row.stage1.reason, IN_THE_PANE);
        rsx! { span { title: "{hover}", "{stage1_cell(&r.row)}" } }
    });
    put(COL_S2, "col-s2", |r| {
        let why = r
            .row
            .stage2
            .as_ref()
            .map(|s| s.why.clone())
            .unwrap_or_default();
        let hover = camerata_ui_core::long_text::for_hover(&why, IN_THE_PANE);
        rsx! { span { title: "{hover}", "{stage2_cell(&r.row)}" } }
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

/// Where the rest of a long hover text is.
const IN_THE_PANE: &str = "The rest is in the side pane.";

fn markers_cell(r: &ReviewRow) -> Element {
    let cell = marker_cell(&r.row);
    let also = camerata_ui_core::tree::place::also_match_chip(&r.row);
    let fold = cell.fold_label();
    let fold_tip = cell.fold_tip();
    rsx! {
        span { class: "mark-cell",
            for chip in cell.shown.iter() {
                span { key: "{chip.class}", class: "{chip.class}", title: "{chip.hover()}", "{chip.label}" }
            }
            if let Some(fold) = fold {
                span { class: "mark-fold", title: "{fold_tip}", "{fold}" }
            }
            if let Some(chip) = also {
                span { class: "{chip.class}", title: "{chip.hover()}", "{chip.label}" }
            }
        }
    }
}

fn headline_cell(r: &ReviewRow) -> Element {
    // No link: a press opens the row itself, like a press anywhere else on it. The pane has the
    // button to the row that carries it.
    let pointer = camerata_ui_core::tree::place::carried_pointer(&r.row);
    rsx! {
        span { class: "site-headline", title: "{r.row.headline}",
            if let Some(text) = pointer {
                span { class: "carried-pointer", "{text}" }
            } else {
                "{r.row.headline}"
            }
        }
    }
}

/// What makes a table row the same row from one read to the next. A place several rules cover
/// is one site key under each of those rules' sub-groups, so the key alone names more than one
/// row; the sub-group is part of the name.
pub(super) fn row_identity(r: &ReviewRow) -> String {
    identity_of(&r.node, &r.row.site_key)
}

pub(super) fn identity_of(node: &str, key: &str) -> String {
    format!("{node}\u{0}{key}")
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
        if let Some(refused) = r.waiting.as_ref() {
            span {
                class: "dec-waiting",
                "data-control": NOT_STORED,
                title: "{not_stored_line(refused.as_deref(), r.row.decision.is_none())}",
                if refused.is_some() { "not stored" } else { "not stored yet" }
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
pub(super) fn group_key_of(index: &TreeIndex, node: &str) -> GroupKey {
    let path = group_path(index, node);
    let depth = index.path_to(node).len().clamp(1, 3);
    GroupKey::from_values(&path[3 - depth..])
}

/// The nodes that have at least one row in the table (a group without rows has no header).
fn nodes_with_rows(index: &TreeIndex, rows: &[ReviewRow]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for r in rows {
        for id in index.path_to(&r.node) {
            out.insert(id);
        }
    }
    out
}

/// The open set of the table, over `nodes`.
fn table_open(
    index: &TreeIndex,
    nodes: &BTreeSet<String>,
    collapsed: &std::collections::HashSet<GroupKey>,
) -> BTreeSet<String> {
    nodes
        .iter()
        .filter(|n| !collapsed.contains(&group_key_of(index, n)))
        .cloned()
        .collect()
}

/// The words of the footer in a group header that has more sites to read.
fn more_text(loaded: &GroupLoad) -> String {
    format!(
        "{} of {} loaded",
        thousands(loaded.read),
        thousands(loaded.total)
    )
}

/// What a group header needs to know of its sub-group's reading, without the rows (a header is
/// drawn for each of thousands of groups; the rows are the table's).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupLoad {
    pub read: usize,
    pub total: usize,
    pub load: Load,
    pub refreshing: bool,
    pub more_label: Option<String>,
}

impl From<&LoadedSites> for GroupLoad {
    fn from(l: &LoadedSites) -> Self {
        Self {
            read: l.rows.len(),
            total: l.total,
            load: l.load.clone(),
            refreshing: l.refreshing,
            more_label: l.show_more_label(),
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
    on_more: Callback<String>,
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
    let more_label = loaded.as_ref().and_then(|l| l.more_label.clone());
    let can_more = loaded
        .as_ref()
        .is_some_and(|l| l.load == Load::Idle || l.refreshing);
    let failed = loaded.as_ref().and_then(|l| match &l.load {
        Load::Failed(m) => Some(m.clone()),
        _ => None,
    });
    let loading = loaded
        .as_ref()
        .is_some_and(|l| l.read == 0 && l.load == Load::Loading);
    let loaded_text = loaded.as_ref().map(more_text);
    let id_more = node.id.clone();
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
                span { class: "sites-error",
                    "Could not read the sites: "
                    RuleWords { text: message }
                    " "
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
            if let (Some(label), true) = (more_label, can_more) {
                span { class: "sites-more",
                    button {
                        class: "btn-edit-sm",
                        onclick: move |e| {
                            e.stop_propagation();
                            on_more.call(id_more.clone());
                        },
                        "{label}"
                    }
                    if let Some(text) = loaded_text { span { "{text}" } }
                }
            }
        }
    }
}

/// Put the cursor on a row of the table a test has mounted, as a jump to it does.
#[cfg(test)]
pub(crate) fn go_to_row(dom: &VirtualDom, key: &str, rule: &str, node: &str) {
    let to = CellAction::GoTo(key.to_string(), rule.to_string(), node.to_string());
    dom.in_scope(ScopeId::APP, || *CELL_ACTION.write() = Some(to));
}

/// Press the arrow of the group `node` in the table a test has mounted.
#[cfg(test)]
pub(crate) fn press_arrow(dom: &VirtualDom, node: &str) {
    let table = TEST_HANDLE.with(|h| h.borrow().expect("the table stored its handle"));
    dom.in_scope(ScopeId::APP, || {
        let key = chorale_core::visible_grouped_view(&table.signal().peek())
            .iter()
            .find_map(|line| match line {
                chorale_core::GroupedRow::Header { label, key, .. } if label == node => {
                    Some(key.clone())
                }
                _ => None,
            })
            .expect("the group is in the table");
        table.toggle_group(key);
    });
}

/// What the table was over when it was last laid out: other filters start at the first row, and a
/// mark that moved is brought into sight.
#[derive(Clone, PartialEq)]
struct LaidOut {
    view: ViewState,
    marked: Option<TreeRef>,
    looks: u32,
}

/// The review table. Props only: it draws `state` and reports what the reviewer does.
#[component]
pub(crate) fn ReviewTable(
    index: Rc<TreeIndex>,
    state: TreeState,
    /// A group opened (`true`) or shut on the table.
    #[props(default)]
    on_open: Callback<(String, bool)>,
    #[props(default)] on_focus_node: Callback<String>,
    #[props(default)] on_focus_site: Callback<(String, String)>,
    #[props(default)] on_tick: Callback<String>,
    #[props(default)] on_goto: Callback<(String, String, String)>,
    #[props(default)] on_more: Callback<String>,
    #[props(default)] on_retry: Callback<String>,
    #[props(default)] on_view: Callback<ViewState>,
    #[props(default)] on_retry_feed: Callback<()>,
    #[props(default)] on_read_rest: Callback<()>,
    /// The reviewer picked another order (#1588). The table is mounted again for it (its key).
    #[props(default)]
    on_order: Callback<ReviewOrder>,
    /// Export CSV of the rows shown (#1588).
    #[props(default)]
    on_export: Callback<()>,
    /// Lines about the filter that is on. Under the buttons, so that a button stays where it was
    /// pressed when they come in.
    #[props(default)]
    under_buttons: Option<Element>,
    /// The Engine Check filter (#1592); `None` where the table is mounted without its sample.
    #[props(default)]
    engine_check: Option<EngineChip>,
    #[props(default)] on_engine_check: Callback<()>,
) -> Element {
    let rows = review_rows(&index, &state);
    // Laid out once, when the table mounts: the caller mounts another table for another order.
    let order = use_hook(|| state.order);
    let status = camerata_ui_core::tree::table::feed_status(&index, &state);
    // The rows the table starts with are made once; later reads reach it through the effect below.
    let initial: Rc<Vec<(RowId, ReviewRow)>> =
        use_hook(|| Rc::new(rows.iter().map(|r| (RowId::new(), r.clone())).collect()));
    let mut row_ids = use_signal(|| {
        initial
            .iter()
            .map(|(id, r)| (row_identity(r), *id))
            .collect::<HashMap<String, RowId>>()
    });
    let handle = super::super::use_table({
        let initial = initial.clone();
        move || {
            let mut table =
                TableState::new(initial.as_ref().clone(), review_columns(order.grouped()));
            // Rows read before the table mounts are all in one view; later reads grow it (below).
            table.page_size = super::super::table::page_size_for(initial.len());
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
    let min_width =
        use_memo(move || review_min_width(&handle.signal().read().column_widths, order.grouped()));
    #[cfg(test)]
    TEST_HANDLE.with(|h| *h.borrow_mut() = Some(handle));
    let mut agreed = use_signal(BTreeMap::<String, bool>::new);

    // What the box showed, the filters and the mark, as the table was last laid out.
    let laid_out = use_hook(|| Rc::new(RefCell::new(Option::<LaidOut>::None)));

    // Keep the table's rows the tree's rows: the same rows are updated in place (the cursor, a
    // tick, a decision), and a different list is set whole. Then bring the open sets together.
    // The table's own open groups, so a click on a group's arrow reaches the tree (it opens the
    // sub-group, reads a stale one again) and not only the table.
    let table_collapsed = use_memo(move || handle.signal().read().collapsed_groups.clone());
    {
        let index_fx = index.clone();
        let open = state.open.clone();
        let now = LaidOut {
            view: state.view.clone(),
            marked: state.in_hand(&index).cloned(),
            looks: state.looks,
        };
        use_effect(use_reactive(
            (&rows, &open, &now),
            move |(rows, open, now)| {
                let _ = table_collapsed.read();
                let mut place = Option::<Place>::None;
                // Compare with the table's own rows without copying them.
                let (structure_changed, changed): (bool, Vec<(RowId, ReviewRow)>) = {
                    let sig = handle.signal();
                    let table = sig.peek();
                    let current = &table.rows;
                    let same_keys = current.len() == rows.len()
                        && current.iter().zip(&rows).all(|((_, a), b)| {
                            a.row.site_key == b.row.site_key && a.node == b.node
                        });
                    if same_keys {
                        let changed = current
                            .iter()
                            .zip(&rows)
                            .filter(|((_, a), b)| a != *b)
                            .map(|((id, _), b)| (*id, b.clone()))
                            .collect();
                        (false, changed)
                    } else {
                        (true, Vec::new())
                    }
                };
                if structure_changed || changed.len() > 200 {
                    let marked = laid_out
                        .borrow()
                        .as_ref()
                        .is_some_and(|b| b.marked.is_some());
                    place = Some(Place::of(&handle.signal().peek(), marked));
                }
                if structure_changed {
                    let mut ids = row_ids.write();
                    let next: Vec<(RowId, ReviewRow)> = rows
                        .iter()
                        .map(|r| {
                            let id = *ids.entry(row_identity(r)).or_insert_with(RowId::new);
                            (id, r.clone())
                        })
                        .collect();
                    drop(ids);
                    handle.set_rows(next);
                } else if changed.len() > 200 {
                    let next: Vec<(RowId, ReviewRow)> = {
                        let sig = handle.signal();
                        let table = sig.peek();
                        table
                            .rows
                            .iter()
                            .zip(&rows)
                            .map(|((id, _), b)| (*id, b.clone()))
                            .collect()
                    };
                    handle.set_rows(next);
                } else {
                    for (id, row) in changed {
                        handle.update_row(id, row);
                    }
                }
                // One view holds every row read: past the usual size the view grows with the rows, so
                // no row is dropped without a word.
                let want = super::super::table::page_size_for(rows.len());
                if handle.signal().peek().page_size < want {
                    let _ = handle.set_page_size(want);
                }
                // The flat table has no groups to open: the tree's open set is left as it is, so
                // Area first shows the same groups open as before.
                'groups: {
                    if !order.grouped() {
                        break 'groups;
                    }
                    let nodes = nodes_with_rows(&index_fx, &rows);
                    let tree_open: BTreeSet<String> = open.intersection(&nodes).cloned().collect();
                    let collapsed = handle.signal().peek().collapsed_groups.clone();
                    let table_now = table_open(&index_fx, &nodes, &collapsed);
                    // Also when rows came in: a group clicked in that moment stays as the click left it.
                    let sync = open_sync(&nodes, &tree_open, &table_now, &agreed.peek());
                    for (node, _) in &sync.to_table {
                        handle.toggle_group(group_key_of(&index_fx, node));
                    }
                    if *agreed.peek() != sync.agreed {
                        agreed.set(sync.agreed);
                    }
                    for change in sync.to_state {
                        on_open.call(change);
                    }
                }
                // The rows and the groups are what they are: now the box goes where it belongs.
                let before = laid_out.borrow_mut().replace(now.clone());
                let Some(before) = before else {
                    super::super::viewer::follow_selected(FOCUSED_ROW_SELECTOR);
                    return;
                };
                let other_filters = !before.view.same_filters(&now.view);
                if other_filters {
                    table_scroll::scroll_box(handle, 0.0);
                } else if let Some(place) = place {
                    let top = place.put_back(&mut handle.signal().write());
                    table_scroll::scroll_box(handle, top);
                }
                if let Some(marked) = now.marked.as_ref() {
                    let asked = before.looks != now.looks;
                    if other_filters || asked || before.marked != now.marked {
                        table_scroll::show_marked(handle, marked);
                    }
                }
            },
        ));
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
            .map(|(_, r)| (r.node.clone(), r.row.site_key.clone()));
        if let Some(found) = found {
            on_focus_site.call(found);
        }
    });

    let header = {
        let index = index.clone();
        let in_hand = state.group_in_hand(&index);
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
            let focused = in_hand.as_ref() == Some(&node.id);
            let loaded = loads.get(&node.id).cloned();
            rsx! {
                GroupHeaderLine { node, focused, loaded, on_focus: on_focus_node, on_more, on_retry }
            }
        })
    };

    // Mounted with the tree's open groups open (the table collapses everything on mount).
    let open_groups: Vec<GroupKey> = if !order.grouped() {
        Vec::new()
    } else {
        let nodes = nodes_with_rows(&index, &rows);
        state
            .open
            .iter()
            .filter(|n| nodes.contains(*n))
            .map(|n| group_key_of(&index, n))
            .collect()
    };
    // Counted over every row read, and never changed by the cursor: a key press takes them as they
    // are.
    let counted = use_hook(|| Rc::new(RefCell::new(Kept::default())));
    let (facets, areas) = counted.borrow_mut().get(
        (state.loaded.stamp(), state.view.clone(), index.clone()),
        || {
            let counted = facets(&state);
            let areas = area_choices(&index, &counted);
            (Rc::new(counted), areas)
        },
    );
    // The filters take the rows out before the table holds them, so the table cannot tell.
    let empty_text = if state.view.is_default() {
        NOTHING_HERE
    } else {
        NO_MATCH
    };
    rsx! {
        if status.progress_line().is_some() || status.failure_line().is_some() {
            div { class: "review-feed", role: "status",
                if let Some(line) = status.progress_line() {
                    span { class: "review-feed-progress", "data-control": "review-feed-progress", "{line}" }
                }
                if let Some(line) = status.failure_line() {
                    span { class: "review-feed-failed", "data-control": "review-feed-failed", "{line}" }
                    button {
                        class: "btn-edit-sm review-feed-retry",
                        "data-control": "review-feed-retry",
                        onclick: move |_| on_retry_feed.call(()),
                        "Retry"
                    }
                }
            }
        }
        ReviewToolbar {
            order,
            on_order,
            on_export,
            areas,
            view: state.view.clone(),
            shown: rows.len(),
            facets,
            engine_check,
            on_engine_check,
            unread_line: status.unread_line(),
            on_view,
            on_read_rest,
        }
        if let Some(lines) = under_buttons {
            {lines}
        }
        div { class: "review-table", style: "--review-min-width: {min_width}px",
            CamerataTable::<ReviewRow> {
                handle,
                open_groups,
                sort_enabled: false,
                resize_enabled: true,
                group_by: if order.grouped() { vec![COL_CATEGORY, COL_RULE, COL_GROUP] } else { Vec::new() },
                load_all: true,
                row_cell_renderers: review_renderers(),
                row_class: RowClass::new(|r: &ReviewRow| Some(row_classes(r))),
                on_row_click,
                group_header_renderer: header,
                widths_key: WIDTHS_KEY.to_string(),
                empty_text,
            }
        }
    }
}

/// The state tabs, the areas, the chips and the search box above the table (#1137, #1789).
#[component]
fn ReviewToolbar(
    order: ReviewOrder,
    on_order: Callback<ReviewOrder>,
    on_export: Callback<()>,
    areas: Vec<AreaChoice>,
    view: ViewState,
    shown: usize,
    /// The number of rows each filter would show, given the others.
    facets: Rc<Facets>,
    engine_check: Option<EngineChip>,
    on_engine_check: Callback<()>,
    unread_line: Option<String>,
    on_view: Callback<ViewState>,
    on_read_rest: Callback<()>,
) -> Element {
    let narrowed = !view.is_default();
    let v_search = view.clone();
    rsx! {
        div {
            class: "review-toolbar",
            // The walkthrough points here for the review queue.
            "data-tour": camerata_ui_core::walkthrough::target::REVIEW_QUEUE,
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
                        "{tab.label()} "
                        span { class: "review-tab-count", "{thousands(facets.tab(tab))}" }
                    }
                }
                // Held is no status of its own: it stays on beside any of them.
                button {
                    class: if view.held { "review-tab review-held active" } else { "review-tab review-held" },
                    "aria-pressed": "{view.held}",
                    "data-control": HELD_SWITCH,
                    title: "Only the rows that hold the export until they are decided, under the status that is on",
                    onclick: {
                        let view = view.clone();
                        move |_| on_view.call(ViewState { held: !view.held, ..view.clone() })
                    },
                    "Held "
                    span { class: "review-tab-count", "{thousands(facets.held)}" }
                }
            }
            div { class: "review-areas", role: "group", "aria-label": "Area",
                button {
                    class: if view.area.is_none() { "review-area active" } else { "review-area" },
                    "aria-pressed": "{view.area.is_none()}",
                    "data-area": ALL_AREAS,
                    title: "Show the findings of every area",
                    onclick: {
                        let view = view.clone();
                        move |_| on_view.call(ViewState { area: None, ..view.clone() })
                    },
                    "All areas"
                }
                for choice in areas {
                    AreaButton {
                        key: "{choice.node}",
                        picked: view.area.as_ref() == Some(&choice.node),
                        choice,
                        on_pick: {
                            let view = view.clone();
                            move |area| on_view.call(ViewState { area: Some(area), ..view.clone() })
                        },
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
                        "{chip.label()} "
                        span { class: "review-tab-count", "{thousands(facets.chip(chip))}" }
                    }
                }
                if let Some(chip) = engine_check {
                    button {
                        class: if chip.on { "review-chip active" } else { "review-chip" },
                        "aria-pressed": "{chip.on}",
                        "data-chip": ENGINE_CHIP,
                        title: "The rows the engine drew for you to check. Each is a card beside the table: say Yes or No.",
                        onclick: move |_| on_engine_check.call(()),
                        "Engine Check "
                        span { class: "review-tab-count", "{thousands(chip.count)}" }
                    }
                }
            }
            input {
                "data-esc": crate::cockpit::esc::KEEPS_ESC_WITH_TEXT,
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
            FacetSelect {
                control: "review-severity",
                label: "Severity",
                all: "Any",
                picked: view.severity.clone(),
                choices: facets.severities.iter().map(|(s, n)| (s.clone(), severity_label(s).to_string(), *n)).collect::<Vec<_>>(),
                on_pick: {
                    let view = view.clone();
                    move |severity| on_view.call(ViewState { severity, ..view.clone() })
                },
            }
            FacetSelect {
                control: "review-kind",
                label: "Kind",
                all: "Any",
                picked: view.kind.clone(),
                choices: facets.kinds.iter().map(|(k, n)| (k.clone(), kind_chip_parts(k).1.to_string(), *n)).collect::<Vec<_>>(),
                on_pick: {
                    let view = view.clone();
                    move |kind| on_view.call(ViewState { kind, ..view.clone() })
                },
            }
            button {
                class: "btn-edit-sm review-export",
                "data-control": "review-export-csv",
                title: "Save the rows shown, in the order shown, as a CSV file (closed groups included)",
                onclick: move |_| on_export.call(()),
                "Export CSV"
            }
            span { class: "review-shown", "data-control": "review-shown",
                "{thousands(shown)} of {thousands(facets.over)} rows shown"
            }
            if let Some(line) = unread_line {
                span { class: "review-unread", "data-control": "review-unread", "{line}" }
                button {
                    class: "btn-edit-sm review-read-rest",
                    "data-control": "review-read-rest",
                    title: "Read every page that is left, so a search and the tabs see all of it",
                    onclick: move |_| on_read_rest.call(()),
                    "Read them"
                }
            }
            if narrowed {
                button {
                    class: "btn-edit-sm review-clear",
                    "data-control": "review-clear",
                    title: "Show every row again",
                    onclick: {
                        let view = view.clone();
                        move |_| on_view.call(view.cleared())
                    },
                    "Clear filters"
                }
            }
        }
    }
}

/// One filter with a choice of values, each with the number of rows it would show.
#[component]
fn FacetSelect(
    control: &'static str,
    label: &'static str,
    /// The words of the choice that filters nothing.
    all: &'static str,
    picked: Option<String>,
    /// The value, its words and its number of rows.
    choices: Vec<(String, String, usize)>,
    on_pick: Callback<Option<String>>,
) -> Element {
    rsx! {
        label { class: "review-order",
            "{label} "
            select {
                "data-control": control,
                "aria-label": "{label} of the rows shown",
                onchange: move |e| {
                    let value = e.value();
                    on_pick.call((!value.is_empty()).then_some(value));
                },
                option { value: "", selected: picked.is_none(), "{all}" }
                for (value , words , n) in choices {
                    option {
                        key: "{value}",
                        value: "{value}",
                        selected: picked.as_ref() == Some(&value),
                        "{words} ({thousands(n)})"
                    }
                }
            }
        }
    }
}

/// The `data-area` of the button that shows every area.
const ALL_AREAS: &str = "all";

/// One area above the table, with the number of rows it shows under the other filters.
#[component]
fn AreaButton(choice: AreaChoice, picked: bool, on_pick: Callback<String>) -> Element {
    let rows = thousands(choice.rows);
    let tip = format!(
        "{}: {rows} {} with the other filters that are on",
        choice.label,
        if choice.rows == 1 { "row" } else { "rows" }
    );
    rsx! {
        button {
            class: if picked { "review-area active" } else { "review-area" },
            "aria-pressed": "{picked}",
            "data-area": "{choice.node}",
            "aria-label": "{tip}",
            title: "{tip}",
            onclick: move |_| on_pick.call(choice.node.clone()),
            "{choice.label} "
            span { class: "review-area-open", "{rows}" }
        }
    }
}

#[cfg(test)]
mod min_width_tests {
    use super::*;

    #[test]
    fn the_minimum_follows_the_widths_in_use_and_resets_to_666() {
        let none = HashMap::new();
        assert_eq!(review_min_width(&none, true), 666.0, "the default minimum");
        let kind = HashMap::from([(COL_KIND, 340.0)]);
        assert_eq!(
            review_min_width(&kind, true),
            666.0 + 250.0,
            "Kind +250 counts whole"
        );
        let loc = HashMap::from([(COL_LOC, 300.0)]);
        assert_eq!(review_min_width(&loc, true), 666.0 - 67.0 + 300.0);
        let small = HashMap::from([(COL_LOC, 40.0), (COL_HEADLINE, 40.0)]);
        assert_eq!(
            review_min_width(&small, true),
            666.0,
            "a flexible column never counts below its floor"
        );
        assert_eq!(
            review_min_width(&none, false),
            666.0 + RULE_ID_WIDTH,
            "the rule column of an order with no group rows counts too"
        );
    }

    #[test]
    fn the_rule_is_a_column_only_where_no_group_row_names_it() {
        let has_rule = |grouped: bool| review_columns(grouped).iter().any(|c| c.id == COL_RULE_ID);
        assert!(!has_rule(true));
        assert!(has_rule(false));
    }
}
