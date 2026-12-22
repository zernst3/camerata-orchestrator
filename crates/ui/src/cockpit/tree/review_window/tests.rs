use std::collections::HashSet;

use camerata_ui_core::test_support::review_fixtures::{dataset_30k, read_every_page};
use camerata_ui_core::tree::state::{TreeIndex, TreeState};
use chorale_core::{visible_grouped_view, GroupedPaginationMode, GroupedRow};

use super::super::review_table::{review_columns, review_rows, COL_CATEGORY, COL_GROUP, COL_RULE};
use super::*;

/// The 30,000 findings as the table holds them, whole.
fn all_rows() -> Vec<(RowId, ReviewRow)> {
    let ds = dataset_30k();
    let index = TreeIndex::new(&ds.tree);
    let mut state = TreeState::default();
    read_every_page(&ds, &index, &mut state);
    review_rows(&index, &state)
        .into_iter()
        .map(|r| (RowId::new(), r))
        .collect()
}

fn table(rows: Vec<(RowId, ReviewRow)>, collapsed: HashSet<GroupKey>) -> TableState<ReviewRow> {
    let mut t = TableState::new(rows, review_columns());
    t.page_size = crate::cockpit::table::page_size_for(t.rows.len());
    t.loaded_row_count = t.page_size;
    t.grouping = vec![COL_CATEGORY, COL_RULE, COL_GROUP];
    t.grouped_pagination = GroupedPaginationMode::Virtualized;
    t.collapsed_groups = collapsed;
    t
}

/// Every group closed but those of the sub-groups `open` answers yes for (and the ones above).
fn closed_but(rows: &[(RowId, ReviewRow)], open: impl Fn(&str) -> bool) -> HashSet<GroupKey> {
    let mut closed = HashSet::new();
    let mut opened = HashSet::new();
    for (_, r) in rows {
        let into = if open(&r.at.node) {
            &mut opened
        } else {
            &mut closed
        };
        into.extend(r.at.keys.iter().cloned());
    }
    closed.difference(&opened).cloned().collect()
}

fn top_of(t: &TableState<ReviewRow>, line: Line<'_>) -> f64 {
    let all = lines_of(t);
    let at = all.iter().position(|l| *l == line).expect("a line");
    tops(t, all.len())[at]
}

/// Our own list of the lines is the table's: same lines, same order, whatever is open.
#[test]
fn the_lines_are_the_ones_the_table_draws() {
    let rows = all_rows();
    let nodes: Vec<String> = rows.iter().map(|(_, r)| r.at.node.clone()).collect();
    let third = nodes[nodes.len() / 3].clone();
    let last = nodes[nodes.len() - 1].clone();
    for collapsed in [
        HashSet::new(),
        closed_but(&rows, |_| false),
        closed_but(&rows, |n| n == third || n == last),
    ] {
        let t = table(rows.clone(), collapsed);
        let theirs = visible_grouped_view(&t);
        let ours = lines_of(&t);
        assert_eq!(ours.len(), theirs.len());
        for (a, b) in ours.iter().zip(&theirs) {
            match (a, b) {
                (Line::Group(k), GroupedRow::Header { key, .. }) => assert_eq!(*k, key),
                (Line::Row(id), GroupedRow::Data(row, _)) => assert_eq!(id, row),
                _ => panic!("a header where the table has a row"),
            }
        }
    }
    let mut flat = table(rows.clone(), HashSet::new());
    flat.grouping = Vec::new();
    assert_eq!(lines_of(&flat).len(), rows.len());
}

/// The rows with every row of the first half of the table missing but one in five: what the table
/// holds part of the way through the loading.
fn part_loaded(rows: &[(RowId, ReviewRow)]) -> Vec<(RowId, ReviewRow)> {
    let half = rows.len() / 2;
    rows.iter()
        .enumerate()
        .filter(|(i, _)| *i >= half || i % 5 == 0)
        .map(|(_, r)| r.clone())
        .collect()
}

/// #1587, rule 6: pages that add thousands of rows above leave the line under the pointer exactly
/// where it is on screen, and the measured heights stay with their own lines.
#[test]
fn a_page_that_adds_rows_above_does_not_move_the_line_under_the_pointer() {
    let whole = all_rows();
    let part = part_loaded(&whole);
    let mut t = table(part, HashSet::new());
    // A reviewer in the middle of the second half, some lines above them measured taller.
    let target = Line::Row(whole[whole.len() * 3 / 4].0);
    let at = lines_of(&t).iter().position(|l| *l == target).unwrap();
    t.row_heights = (0..at).step_by(7).map(|i| (i, 61.0)).collect();
    t.scroll_top = top_of(&t, target) - 130.0;
    let tall = match lines_of(&t)[at - at % 7 - 7] {
        Line::Row(id) => Line::Row(id),
        Line::Group(_) => panic!("a row was wanted"),
    };

    let done = rewrite(
        &t,
        Some(whole.clone()),
        None,
        Hold {
            pointer: Some(at),
            cursor: None,
        },
    );
    let now = &done.table;
    assert_eq!(now.rows.len(), whole.len());
    let on_screen = top_of(now, target) - now.scroll_top;
    assert!((on_screen - 130.0).abs() < 0.01, "it moved to {on_screen}");
    assert!((done.scroll_by - (now.scroll_top - t.scroll_top)).abs() < 0.01);
    assert!(done.scroll_by > 40_000.0, "thousands of rows went in above");
    let lines = lines_of(now);
    let tall_at = lines.iter().position(|l| *l == tall).unwrap();
    assert_eq!(now.row_heights.get(&tall_at), Some(&61.0));
    assert_eq!(lines[done.pointer.unwrap()], target, "the pointer's line");
    assert_eq!(now.data_generation, t.data_generation + 1);
    assert!(now.page_size >= whole.len());
}

/// With no pointer over the table the cursor's row is held; with neither, the first line on
/// screen; at the very top with neither, the top.
#[test]
fn the_cursor_is_held_next_then_the_first_line_on_screen_then_the_top() {
    let whole = all_rows();
    let mut t = table(part_loaded(&whole), HashSet::new());
    let cursor = Line::Row(whole[whole.len() * 3 / 4].0);
    t.scroll_top = top_of(&t, cursor) - 200.0;
    let held = |hold: Hold<'_>| rewrite(&t, Some(whole.clone()), None, hold).table;

    let by_cursor = held(Hold {
        pointer: None,
        cursor: Some(cursor),
    });
    assert!((top_of(&by_cursor, cursor) - by_cursor.scroll_top - 200.0).abs() < 0.01);

    let first = lines_of(&t)[(t.scroll_top / 40.0) as usize];
    let was = top_of(&t, first) - t.scroll_top;
    let by_first = held(Hold::default());
    assert!((top_of(&by_first, first) - by_first.scroll_top - was).abs() < 0.01);

    let mut at_top = t.clone();
    at_top.scroll_top = 0.0;
    let still = rewrite(&at_top, Some(whole.clone()), None, Hold::default());
    assert_eq!(still.table.scroll_top, 0.0);
    assert_eq!(still.scroll_by, 0.0);
}

/// Closing a group far above takes its rows out from under the reviewer without moving them.
#[test]
fn a_group_closed_above_does_not_move_the_cursors_line() {
    let whole = all_rows();
    let mut t = table(whole.clone(), HashSet::new());
    let cursor = Line::Row(whole[whole.len() / 2].0);
    t.scroll_top = top_of(&t, cursor) - 90.0;
    let first_group = whole[0].1.at.keys[0].clone();
    let done = rewrite(
        &t,
        None,
        Some([first_group].into_iter().collect()),
        Hold {
            pointer: None,
            cursor: Some(cursor),
        },
    );
    assert!(done.scroll_by < 0.0);
    assert!((top_of(&done.table, cursor) - done.table.scroll_top - 90.0).abs() < 0.01);
    assert_eq!(done.table.data_generation, t.data_generation);
}

/// A cursor on a line the table does not draw asks for a scroll that puts it on screen; one that
/// is drawn asks for none.
#[test]
fn a_cursor_outside_the_drawn_lines_is_scrolled_to() {
    let whole = all_rows();
    let mut t = table(whole.clone(), HashSet::new());
    let far = Line::Row(whole[whole.len() - 40].0);
    let top = scroll_to_draw(&t, far).expect("30,000 rows down is not drawn");
    let on_screen = top_of(&t, far) - top;
    assert!(on_screen > HEADER_PX && on_screen < t.viewport_height / 2.0);
    t.scroll_top = top;
    assert_eq!(scroll_to_draw(&t, far), None);
    assert_eq!(scroll_to_draw(&t, Line::Row(RowId::new())), None);
}
