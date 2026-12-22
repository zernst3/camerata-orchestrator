//! What the review table draws of its lines, and how its rows are changed under a reviewer who is
//! working in it (#1587).
//!
//! The table holds every finding (30,000 on a big inspection) and draws the lines around the
//! viewport. chorale keeps the scroll offset and the measured line heights in its state, both by
//! line number, so a page that adds lines above the viewport would move everything the reviewer
//! looks at, and chorale's own `set_rows` goes back to the top. Here a change of the rows (or of
//! the open groups) is one write that carries the heights over to the lines' new numbers and moves
//! the offset by exactly what was added or taken above one line that stays where it is: the line
//! under the pointer, else the cursor's, else the first one on screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chorale_core::{visible_window_variable, GroupKey, TableState};

use super::review_table::ReviewRow;
use crate::cockpit::RowId;

/// Lines drawn past each edge of the viewport, so a quick scroll meets rows and not a gap.
pub(super) const BUFFER_LINES: usize = 20;

/// The table's sticky header row covers this much of the top of the viewport, in pixels. Only for
/// deciding whether the cursor's line is on screen; the browser does the exact last step.
const HEADER_PX: f64 = 28.0;

/// One line of the table: a group's header, or a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Line<'a> {
    Group(&'a GroupKey),
    Row(RowId),
}

/// The lines the table shows, top to bottom: what `chorale_core::visible_grouped_view` answers,
/// without copying a row (it is asked for on every cursor move). The rows of one group stand
/// together (they come in tree order), so a header is due where the group changes.
pub(super) fn lines<'a>(
    rows: &'a [(RowId, ReviewRow)],
    collapsed: &HashSet<GroupKey>,
    grouped: bool,
) -> Vec<Line<'a>> {
    if !grouped {
        return rows.iter().map(|(id, _)| Line::Row(*id)).collect();
    }
    let mut out = Vec::new();
    let mut last: Option<&'a super::review_table::GroupAt> = None;
    let mut open = false;
    for (id, row) in rows {
        let at: &'a super::review_table::GroupAt = &row.at;
        if !last.is_some_and(|l| std::ptr::eq(l, at)) {
            let mut shown = true;
            for depth in 0..at.keys.len() {
                if !shown {
                    break;
                }
                let same = last.is_some_and(|l| l.path[..=depth] == at.path[..=depth]);
                if !same {
                    out.push(Line::Group(&at.keys[depth]));
                }
                shown = !collapsed.contains(&at.keys[depth]);
            }
            open = shown;
            last = Some(at);
        }
        if open {
            out.push(Line::Row(*id));
        }
    }
    out
}

/// The lines of the table as its state has them.
pub(super) fn lines_of(table: &TableState<ReviewRow>) -> Vec<Line<'_>> {
    lines(
        &table.rows,
        &table.collapsed_groups,
        !table.grouping.is_empty(),
    )
}

/// The top edge of every line and the bottom of the last one, from the measured heights.
fn tops(table: &TableState<ReviewRow>, lines: usize) -> Vec<f64> {
    let mut at = 0.0;
    let mut out = Vec::with_capacity(lines + 1);
    out.push(at);
    for i in 0..lines {
        at += table
            .row_heights
            .get(&i)
            .copied()
            .unwrap_or(table.row_height);
        out.push(at);
    }
    out
}

/// What the reviewer is on, for [`rewrite`]: the line under the pointer (its number as drawn) and
/// the finding or the group under the cursor.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hold<'a> {
    pub pointer: Option<usize>,
    pub cursor: Option<Line<'a>>,
}

/// A table with its rows or its open groups changed, and what the scroller must follow with.
pub(super) struct Rewrite {
    pub table: TableState<ReviewRow>,
    /// How far the scroller moves so the held line stays where it is.
    pub scroll_by: f64,
    /// The new number of the line under the pointer.
    pub pointer: Option<usize>,
}

/// `table` with `rows` (and `collapsed` groups) in place of its own, everything the reviewer sees
/// left where it is. The caller scrolls the element by `scroll_by`.
pub(super) fn rewrite(
    table: &TableState<ReviewRow>,
    rows: Option<Vec<(RowId, ReviewRow)>>,
    collapsed: Option<HashSet<GroupKey>>,
    hold: Hold<'_>,
) -> Rewrite {
    let mut next = table.clone();
    if let Some(rows) = rows {
        // One view holds every row, however many there are.
        next.page_size = super::super::table::page_size_for(rows.len());
        next.loaded_row_count = next.page_size;
        next.page = 0;
        next.rows = Arc::new(rows);
        next.data_generation = table.data_generation.wrapping_add(1);
    }
    if let Some(collapsed) = collapsed {
        next.collapsed_groups = collapsed;
    }
    let before = lines_of(table);
    let (heights, scroll_top, pointer) = {
        let after = lines_of(&next);
        let number: HashMap<Line<'_>, usize> =
            after.iter().enumerate().map(|(i, l)| (*l, i)).collect();
        let heights: HashMap<usize, f64> = table
            .row_heights
            .iter()
            .filter_map(|(i, h)| Some((*number.get(before.get(*i)?)?, *h)))
            .collect();
        let old_tops = tops(table, before.len());
        let held = held_line(table, &before, &old_tops, &number, hold);
        let scroll_top = held.map_or(0.0, |i| {
            let to = number[&before[i]];
            let new_top: f64 = (0..to)
                .map(|l| heights.get(&l).copied().unwrap_or(table.row_height))
                .sum();
            (table.scroll_top + new_top - old_tops[i]).max(0.0)
        });
        let pointer = hold
            .pointer
            .and_then(|i| number.get(before.get(i)?).copied());
        (heights, scroll_top, pointer)
    };
    next.row_heights = heights;
    next.scroll_top = scroll_top;
    Rewrite {
        scroll_by: scroll_top - table.scroll_top,
        table: next,
        pointer,
    }
}

/// The line that must not move: the one under the pointer, else the cursor's when it is on screen,
/// else the first line on screen that is still there, else the nearest one above it. `None` keeps
/// the top: nobody has scrolled, pointed or put the cursor anywhere yet, so the first findings
/// stay in view as the table fills.
fn held_line(
    table: &TableState<ReviewRow>,
    before: &[Line<'_>],
    tops: &[f64],
    number: &HashMap<Line<'_>, usize>,
    hold: Hold<'_>,
) -> Option<usize> {
    let kept = |i: &usize| before.get(*i).is_some_and(|l| number.contains_key(l));
    let bottom = table.scroll_top + table.viewport_height;
    let first = tops[1..].partition_point(|b| *b <= table.scroll_top);
    let end = tops.partition_point(|t| *t < bottom).min(before.len());
    let on_screen = first..end;
    let pointer = hold.pointer.filter(|i| on_screen.contains(i)).filter(kept);
    let cursor = hold.cursor.and_then(|c| {
        on_screen
            .clone()
            .find(|i| before[*i] == c)
            .filter(|i| kept(i))
    });
    if pointer.is_some() || cursor.is_some() {
        return pointer.or(cursor);
    }
    if table.scroll_top <= 0.0 {
        return None;
    }
    on_screen
        .clone()
        .find(kept)
        .or_else(|| (0..first.min(before.len())).rev().find(kept))
}

/// Where to scroll so the line `target` is drawn, when it is outside the lines drawn now: it lands
/// a third of the way down the viewport. `None` when it is drawn (the browser brings it into view
/// by the least scroll) or is no line of the table.
pub(super) fn scroll_to_draw(table: &TableState<ReviewRow>, target: Line<'_>) -> Option<f64> {
    let all = lines_of(table);
    let at = all.iter().position(|l| *l == target)?;
    let drawn = visible_window_variable(
        &table.row_heights,
        table.scroll_top,
        table.viewport_height,
        table.row_height,
        all.len(),
        // The last lines drawn past the edge may not be laid out yet; count half of them.
        BUFFER_LINES / 2,
    );
    if (drawn.start_index..=drawn.end_index).contains(&at) {
        return None;
    }
    let top = tops(table, at)[at];
    Some((top - HEADER_PX - table.viewport_height / 3.0).max(0.0))
}

/// The scroller of the review table.
const SCROLLER: &str = "document.querySelector('.review-table [id^=\"chorale-scroll-\"]')";

/// The script that moves the scroller by `px`, run after the changed lines are in the page.
/// Relative, so a wheel turned meanwhile is kept.
pub(super) fn scroll_by_js(px: f64) -> String {
    format!("var e={SCROLLER};if(e)e.scrollTop+={px};")
}

/// The script that puts the scroller at `top`.
pub(super) fn scroll_to_js(top: f64) -> String {
    format!("var e={SCROLLER};if(e)e.scrollTop={top};")
}

/// Says which line the pointer is over, by its number, each time that changes (-1: over none).
pub(super) const POINTER_JS: &str = r#"
(function () {
  if (window.__camerataReviewPointerOff) window.__camerataReviewPointerOff();
  let last = -1;
  const over = (e) => {
    const tr = e.target && e.target.closest
      ? e.target.closest('.review-table tr[data-chorale-index], .review-table tr[data-chorale-group-index]')
      : null;
    const at = tr
      ? Number(tr.getAttribute('data-chorale-index') || tr.getAttribute('data-chorale-group-index'))
      : -1;
    if (at === last) return;
    last = at;
    dioxus.send(at);
  };
  const out = (e) => { if (!e.relatedTarget && last !== -1) { last = -1; dioxus.send(-1); } };
  document.addEventListener('mouseover', over, true);
  document.addEventListener('mouseout', out, true);
  window.__camerataReviewPointerOff = () => {
    document.removeEventListener('mouseover', over, true);
    document.removeEventListener('mouseout', out, true);
  };
})();
"#;

#[cfg(test)]
mod tests;
