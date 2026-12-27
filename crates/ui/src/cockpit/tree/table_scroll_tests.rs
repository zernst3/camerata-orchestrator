use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::state::{LoadedSites, TreeIndex, TreeState};
use chorale_core::{set_rows, RowId};

use super::super::review_table::{review_columns, review_rows, row_identity};
use super::*;

/// A flat table of every row of the made-up inspection, each line measured at 50.
fn table() -> TableState<ReviewRow> {
    let data = dataset_base();
    let index = TreeIndex::new(&data.tree);
    let mut state = TreeState::default();
    for (node, rows) in &data.node_rows {
        if !index.holds_sites(node) {
            continue;
        }
        let rows = rows.iter().map(|&i| data.rows[i].clone().into());
        let rows: Vec<_> = rows.collect();
        let loaded = LoadedSites {
            total: rows.len(),
            rows,
            first_page_in: true,
            ..LoadedSites::default()
        };
        state.loaded.insert(node.clone(), loaded);
    }
    let rows = review_rows(&index, &state).into_iter();
    let rows: Vec<_> = rows.map(|r| (RowId::new(), r)).collect();
    assert!(rows.len() > 20, "a table longer than its box");
    let mut table = TableState::new(rows, review_columns(false));
    table.row_heights = (0..table.rows.len()).map(|i| (i, 50.0)).collect();
    table
}

/// `table` with the rows that `keep` keeps, as the table itself takes them: at the top, with
/// nothing measured.
fn with_rows(table: &TableState<ReviewRow>, keep: impl Fn(usize) -> bool) -> TableState<ReviewRow> {
    let rows = table.rows.iter().enumerate().filter(|(i, _)| keep(*i));
    let next = set_rows(table, rows.map(|(_, r)| r.clone()).collect());
    assert_eq!(next.scroll_top, 0.0, "why the place has to be put back");
    assert!(next.row_heights.is_empty());
    next
}

fn first_in_the_box(table: &TableState<ReviewRow>) -> (String, f64) {
    let place = Place::of(table, true);
    (place.from_top[0].clone(), place.out)
}

#[test]
fn a_row_that_goes_leaves_the_others_where_they_were() {
    let mut before = table();
    before.scroll_top = 10.0 * 50.0 + 13.0;
    let top = first_in_the_box(&before);
    assert_eq!(top, (row_identity(&before.rows[10].1), 13.0));

    // A row under the top one, and one far above the box.
    for gone in [12, 2] {
        let mut after = with_rows(&before, |i| i != gone);
        let down = Place::of(&before, true).put_back(&mut after);
        assert_eq!(first_in_the_box(&after), top, "without row {gone}");
        assert_eq!(down, after.scroll_top);
        assert_eq!(down, if gone < 10 { 463.0 } else { 513.0 });
    }

    // The top row itself: the next one stands at the top, and none is hidden above it.
    let mut after = with_rows(&before, |i| i != 10);
    Place::of(&before, true).put_back(&mut after);
    assert_eq!(
        first_in_the_box(&after),
        (row_identity(&before.rows[11].1), 0.0)
    );
}

/// Pages of rows come in while the reader looks at the start of the list, and above it too.
#[test]
fn the_start_of_the_list_stays_in_the_box_while_rows_are_read() {
    let all = table();
    let part = with_rows(&all, |i| i > 5);
    for (marked, down) in [(false, 0.0), (true, 300.0)] {
        let mut after = with_rows(&all, |_| true);
        after.row_heights = all.row_heights.clone();
        assert_eq!(Place::of(&part, marked).put_back(&mut after), down);
    }
}

#[test]
fn a_place_of_which_nothing_is_left_becomes_the_end_of_the_list() {
    let mut before = table();
    before.scroll_top = 15.0 * 50.0;
    let mut after = with_rows(&before, |i| i < 5);
    Place::of(&before, true).put_back(&mut after);
    assert_eq!(after.scroll_top, 200.0);
    let mut none = with_rows(&before, |_| false);
    assert_eq!(Place::of(&before, true).put_back(&mut none), 0.0);
}

#[test]
fn a_marked_row_out_of_the_box_says_how_far_to_go_and_one_in_it_says_nothing() {
    let mut table = table();
    let marked = |table: &TableState<ReviewRow>, i: usize| {
        let row = &table.rows[i].1;
        TreeRef::Site {
            node: row.node.clone(),
            key: row.row.site_key.clone(),
        }
    };
    table.scroll_top = 300.0;
    // The box is 500 high, 40 of it the head of the table: lines 6 to 15 are whole in it.
    assert_eq!(to_show(&table, &marked(&table, 6)), None);
    assert_eq!(to_show(&table, &marked(&table, 14)), None);
    assert_eq!(to_show(&table, &marked(&table, 2)), Some(100.0));
    let down = to_show(&table, &marked(&table, 18)).expect("below the box");
    table.scroll_top = down;
    assert_eq!(to_show(&table, &marked(&table, 18)), None, "and no further");
    let gone = TreeRef::Node("no such group".to_string());
    assert_eq!(to_show(&table, &gone), None);
}

/// Both scripts look for the box that scrolls, not for the frame around it whose id starts alike.
#[test]
fn the_box_is_the_one_that_scrolls() {
    for js in [scroll_box_js(0.0), show_marked_js(None)] {
        assert!(js.contains(r#":not([id$="-kb"])"#), "{js}");
    }
    // At once, and again when the new lines are drawn.
    assert_eq!(scroll_box_js(40.0).matches("go()").count(), 1);
    assert!(scroll_box_js(40.0).contains("requestAnimationFrame(go)"));
}

/// A link in the pane beside the table moves no page that shows the table; a button far below it
/// always comes up.
#[test]
fn only_a_door_from_elsewhere_moves_a_page_that_shows_the_table() {
    assert!(come_to_table_js(true).contains("if (true && box)"));
    assert!(come_to_table_js(false).contains("if (false && box)"));
}
