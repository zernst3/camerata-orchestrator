//! Where the table's own box is scrolled to when its rows change (tester, 26 December, points 2
//! and 3).
//!
//! The table draws only the lines that are in its box, and it works out which from its own idea of
//! how far down the box is. A new list of rows sets that idea to the top while the box itself
//! stays where it was: the first lines were drawn, out of sight, and the box was empty until
//! somebody scrolled. So the two are kept together here:
//!
//! * another filter starts at the first row, and the row that stays marked is brought into the box;
//! * the same filters with other rows (a decision took one away, a page read again) keep the line
//!   that was at the top where it was.

use std::collections::HashMap;

use camerata_ui_core::tree::state::TreeRef;
use chorale_core::{visible_grouped_view, GroupedRow, TableState};
use chorale_dioxus::UseTableHandle;
use dioxus::prelude::{GlobalSignal, ReadableExt, Signal};

use super::review_table::{row_identity, ReviewRow};

/// The table's own box, the one element that scrolls the rows. The frame around it that takes the
/// keys has the same id with `-kb` after it, and comes first.
const BOX: &str =
    "#camerata-tree-region .review-table [id^=\"chorale-scroll-\"]:not([id$=\"-kb\"])";

/// The line of what is marked.
const MARKED: &str = super::FOCUSED_ROW_SELECTOR;

/// What each line of the table is, from the top: a group's node id, or a row's identity.
fn lines(table: &TableState<ReviewRow>) -> Vec<String> {
    if table.grouping.is_empty() {
        return table.rows.iter().map(|(_, r)| row_identity(r)).collect();
    }
    visible_grouped_view(table)
        .iter()
        .map(|line| match line {
            GroupedRow::Header { label, .. } => label.clone(),
            GroupedRow::Data(_, r) => row_identity(r),
            // A kind of line this table never has. It keeps its place in the count.
            _ => String::new(),
        })
        .collect()
}

fn height(table: &TableState<ReviewRow>, line: usize) -> f64 {
    let measured = table.row_heights.get(&line).copied();
    measured.unwrap_or(table.row_height).max(0.0)
}

/// How far down line `line` begins, as the table itself works it out.
fn top_of(table: &TableState<ReviewRow>, line: usize) -> f64 {
    (0..line).map(|i| height(table, i)).sum()
}

/// What the box showed before its rows changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Place {
    /// The lines from the one at the top of the box on, and how far the first is scrolled out.
    from_top: Vec<String>,
    out: f64,
    /// The box is at its top and nothing is marked in it: the reader sees the start of the list,
    /// and goes on seeing it while more rows are read, wherever those come in.
    at_start: bool,
    /// The heights the table has measured, by line.
    heights: HashMap<String, f64>,
}

impl Place {
    pub(super) fn of(table: &TableState<ReviewRow>, marked: bool) -> Self {
        let lines = lines(table);
        let mut top = 0.0;
        let mut at = 0;
        while at + 1 < lines.len() && top + height(table, at) <= table.scroll_top {
            top += height(table, at);
            at += 1;
        }
        Self {
            out: (table.scroll_top - top).max(0.0),
            at_start: table.scroll_top <= 0.0 && !marked,
            heights: table
                .row_heights
                .iter()
                .filter_map(|(i, h)| Some((lines.get(*i)?.clone(), *h)))
                .collect(),
            from_top: lines.into_iter().skip(at).collect(),
        }
    }

    /// Put `table`, whose rows are other ones now, back to this place: the first line that is still
    /// there stands where the top line stood. Returns how far down the box has to be.
    pub(super) fn put_back(&self, table: &mut TableState<ReviewRow>) -> f64 {
        let lines = lines(table);
        for (i, line) in lines.iter().enumerate() {
            if let Some(h) = self.heights.get(line) {
                table.row_heights.insert(i, *h);
            }
        }
        let at: HashMap<&String, usize> = lines.iter().enumerate().map(|(i, l)| (l, i)).collect();
        let stays = self.from_top.iter().enumerate();
        let stays = stays.filter_map(|(n, l)| Some((n, *at.get(l)?))).next();
        table.scroll_top = match stays {
            _ if self.at_start => 0.0,
            Some((0, line)) => top_of(table, line) + self.out,
            Some((_, line)) => top_of(table, line),
            // Nothing of it is left: the end of the list, which is where the place was.
            None => top_of(table, lines.len().saturating_sub(1)),
        };
        table.scroll_top
    }
}

/// How far down the box has to be for `marked` to be in it, or `None` when it is, or when the
/// table does not draw it.
pub(super) fn to_show(table: &TableState<ReviewRow>, marked: &TreeRef) -> Option<f64> {
    let wanted = match marked {
        TreeRef::Node(id) => id.clone(),
        TreeRef::Site { node, key } => super::review_table::identity_of(node, key),
    };
    let line = lines(table).iter().position(|l| *l == wanted)?;
    let (top, height) = (top_of(table, line), height(table, line));
    // The head of the table stays at the top of the box, over the rows; it is about a row high.
    let room = (table.viewport_height - table.row_height - height).max(0.0);
    if top < table.scroll_top {
        Some(top)
    } else if top > table.scroll_top + room {
        Some(top - room)
    } else {
        None
    }
}

/// Scroll the box to `top`: at once, so that no empty box is seen, and again after the table has
/// drawn, when its new lines give it the height.
pub(super) fn scroll_box(handle: UseTableHandle<ReviewRow>, top: f64) {
    handle.set_scroll(top);
    dioxus::document::eval(&scroll_box_js(top));
}

fn scroll_box_js(top: f64) -> String {
    format!(
        "(() => {{ const go = () => {{ \
             const box = document.querySelector('{BOX}'); \
             if (box) box.scrollTop = {top}; }}; \
           go(); requestAnimationFrame(() => requestAnimationFrame(go)); }})();"
    )
}

/// Bring what is marked into sight: the box to it when it is far away, then the last bit by where
/// the line really is, and the page around the box. The page follows once, and again only when the
/// box has moved the line: a page that moves without need slides under the next press (#1193).
pub(super) fn show_marked(handle: UseTableHandle<ReviewRow>, marked: &TreeRef) {
    let far = to_show(&handle.signal().peek(), marked);
    if let Some(top) = far {
        handle.set_scroll(top);
    }
    dioxus::document::eval(&show_marked_js(far));
}

fn show_marked_js(far: Option<f64>) -> String {
    let far = far.map_or("null".to_string(), |top| top.to_string());
    format!(
        "(() => {{ const far = {far}; let tries = 0, still = 0, followed = false; \
           const step = () => {{ \
             const box = document.querySelector('{BOX}'); \
             const line = document.querySelector('{MARKED}'); \
             const row = line && (line.closest('tr') || line); \
             if (box && tries === 0 && far !== null) box.scrollTop = far; \
             if (row) {{ \
               let moved = 0; \
               if (box) {{ \
                 const head = box.querySelector('thead'); \
                 const top = box.getBoundingClientRect().top + (head ? head.getBoundingClientRect().height : 0); \
                 const end = box.getBoundingClientRect().top + box.clientHeight; \
                 const at = row.getBoundingClientRect(); \
                 moved = at.top < top ? at.top - top : Math.max(0, Math.min(at.bottom - end, at.top - top)); \
                 if (Math.abs(moved) > 1) box.scrollTop += moved; \
               }} \
               if (!followed || Math.abs(moved) > 1) row.scrollIntoView({{ block: 'nearest' }}); \
               followed = true; \
               still = Math.abs(moved) > 1 ? 0 : still + 1; \
             }} \
             if (++tries < 30 && still < 3) requestAnimationFrame(step); \
           }}; \
           requestAnimationFrame(() => requestAnimationFrame(step)); }})();"
    )
}

/// A row was asked for. From elsewhere on the page the table's buttons come to the top, so that
/// what was marked is seen. From the table's own pane (`from_pane`) the page stays where it is,
/// unless the table's box is out of the window, or all but out of it.
pub(super) fn come_to_table(from_pane: bool) {
    dioxus::document::eval(&come_to_table_js(from_pane));
}

fn come_to_table_js(from_pane: bool) -> String {
    format!(
        "(() => {{ const region = document.getElementById('camerata-tree-region'); \
           const box = document.querySelector('{BOX}'); \
           if (!region) return; \
           if ({from_pane} && box) {{ \
             const at = box.getBoundingClientRect(); \
             const seen = Math.min(at.bottom, window.innerHeight) - Math.max(at.top, 0); \
             if (seen >= Math.min(at.height, 160)) return; \
           }} \
           region.scrollIntoView({{ block: 'start' }}); }})();"
    )
}

/// "Continue where you left off" was pressed on a project with a finished inspection.
pub(crate) static OPEN_AT_TABLE: GlobalSignal<bool> = Signal::global(|| false);

/// Bring the table's buttons to the top of the page. What is above them is still being read when
/// the page opens, and grows: they are kept there for three seconds, or until the person does
/// something.
pub(super) fn open_at_table() {
    dioxus::document::eval(OPEN_AT_TABLE_JS);
}

const OPEN_AT_TABLE_JS: &str = "(() => { \
    let on = true; \
    const end = () => { on = false; }; \
    for (const type of ['wheel', 'pointerdown', 'keydown', 'touchstart']) \
      window.addEventListener(type, end, { capture: true, once: true }); \
    const until = performance.now() + 3000; \
    const step = () => { \
      const region = document.getElementById('camerata-tree-region'); \
      if (!on || !region) return; \
      if (Math.abs(region.getBoundingClientRect().top - 48) > 2) \
        region.scrollIntoView({ block: 'start' }); \
      if (performance.now() < until) requestAnimationFrame(step); }; \
    requestAnimationFrame(step); })();";

#[cfg(test)]
#[path = "table_scroll_tests.rs"]
mod tests;
