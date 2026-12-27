//! Unit tests of what a sheet leaves out: a column no row has a value for, and a review level said
//! twice in one cell.

use std::collections::BTreeMap;

use super::sheets::reviewed_by_cell;
use super::tables::{Cell, Col, Table};

fn table(rows: Vec<Vec<Cell>>) -> Table {
    let mut table = Table::new(
        "All problems",
        vec![
            Col::plain("Problem", 10.0),
            Col::plain("Also found at", 10.0).only_when_used(),
            Col::plain("Effort", 10.0),
        ],
    );
    table.rows = rows;
    table
}

fn headers(t: &Table) -> Vec<&str> {
    t.cols.iter().map(|c| c.header.as_str()).collect()
}

fn text(t: &str) -> Cell {
    Cell::Text(t.to_string())
}

#[test]
fn a_column_without_a_value_is_left_out_and_the_cells_behind_it_keep_their_column() {
    let mut t = table(vec![
        vec![text("a"), Cell::Empty, text("low")],
        vec![text("b"), text(" "), text("high")],
    ]);
    t.leave_out_unused();
    assert_eq!(headers(&t), ["Problem", "Effort"]);
    for (row, effort) in t.rows.iter().zip(["low", "high"]) {
        assert_eq!(row.len(), 2);
        assert!(matches!(&row[1], Cell::Text(s) if s == effort));
    }
}

#[test]
fn a_column_with_one_value_stays_and_so_does_an_empty_one_that_is_not_marked() {
    let mut t = table(vec![
        vec![text("a"), Cell::Empty, Cell::Empty],
        vec![text("b"), text("src/b.ts:4"), Cell::Empty],
    ]);
    t.leave_out_unused();
    assert_eq!(headers(&t), ["Problem", "Also found at", "Effort"]);
    let mut empty = table(Vec::new());
    empty.leave_out_unused();
    assert_eq!(headers(&empty), ["Problem", "Effort"]);
}

#[test]
fn the_places_reviewed_with_others_like_them_are_one_number() {
    let levels = BTreeMap::from([
        ("engine_verified".to_string(), 1),
        ("personally_reviewed".to_string(), 2),
        ("reviewed_as_pattern:SEC-A-1".to_string(), 3),
        ("reviewed_as_pattern:SEC-B-1".to_string(), 4),
        ("unknown".to_string(), 9),
    ]);
    assert_eq!(
        reviewed_by_cell(&levels),
        "2 reviewed in person, 7 reviewed with others like it, 1 engine verified"
    );
}
