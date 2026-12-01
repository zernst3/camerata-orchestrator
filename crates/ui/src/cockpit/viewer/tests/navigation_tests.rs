//! The table plumbing the viewer needs: reaching a row whose group is collapsed, and refusing
//! one the table no longer holds.

use super::*;
use chorale_core::{
    collapse_all_groups, remove_rows, set_filter, set_grouping, toggle_group, visible_grouped_view,
    ColumnId, FilterValue, GroupedRow, RowId, TableState,
};

fn finding(rule: &str, path: &str, line: usize) -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "me/api", "path": path, "line": line, "rule_id": rule, "severity": "high",
        "snippet": format!("s{line}"), "detail": "d", "status": "active", "kind": "defect"
    }))
    .expect("fixture")
}

fn queue(rows: &[FindingView]) -> TableState<FindingView> {
    let pairs = rows.iter().map(|f| (RowId::new(), f.clone())).collect();
    super::super::scan::finding_table_state(pairs, vec!["me/api".into()], false)
}

fn collapsed_queue(rows: &[FindingView]) -> TableState<FindingView> {
    let state = set_grouping(
        &queue(rows),
        vec![super::super::scan::RULE_GROUP_COLUMN, ColumnId("file")],
    );
    collapse_all_groups(&state)
}

fn visible(state: &TableState<FindingView>) -> Vec<String> {
    visible_grouped_view(state)
        .into_iter()
        .filter_map(|r| match r {
            GroupedRow::Data(_, f) => Some(finding_key(&f)),
            _ => None,
        })
        .collect()
}

fn open(mut state: TableState<FindingView>, plan: &Reach) -> TableState<FindingView> {
    let Reach::NeedsExpand(groups) = plan else {
        panic!("expected NeedsExpand, got {plan:?}");
    };
    for g in groups {
        state = toggle_group(&state, g);
    }
    state
}

#[test]
fn opening_the_groups_that_hold_a_row_makes_it_reachable_and_nothing_else() {
    let rows = vec![
        finding("R-A", "a.rs", 10),
        finding("R-A", "b.rs", 20),
        finding("R-B", "c.rs", 30),
    ];
    let state = collapsed_queue(&rows);
    assert!(visible(&state).is_empty(), "everything starts collapsed");
    let target = finding_key(&rows[1]);

    let plan = plan_reach(&state, &target);
    assert!(
        matches!(&plan, Reach::NeedsExpand(g) if g.len() == 2),
        "{plan:?}"
    );
    let state = open(state, &plan);
    // Only that file's row appeared: its sibling file and the other rule stay collapsed.
    assert_eq!(visible(&state), vec![target.clone()]);
    assert_eq!(plan_reach(&state, &target), Reach::Visible);
}

#[test]
fn a_row_in_an_already_open_group_needs_only_the_closed_one() {
    let rows = vec![finding("R-A", "a.rs", 10), finding("R-A", "b.rs", 20)];
    let state = collapsed_queue(&rows);
    let Reach::NeedsExpand(first) = plan_reach(&state, &finding_key(&rows[0])) else {
        panic!()
    };
    // Open the rule group only (the first of the two keys).
    let state = toggle_group(&state, &first[0]);
    let Reach::NeedsExpand(hiding) = plan_reach(&state, &finding_key(&rows[1])) else {
        panic!()
    };
    assert_eq!(hiding.len(), 1, "just the file group");
}

#[test]
fn the_group_keys_come_from_the_tables_own_grouping() {
    let rows = vec![finding("R-A", "a.rs", 10), finding("R-A", "b.rs", 20)];
    let target = finding_key(&rows[0]);
    // Grouped by file only (an order preset would do this): one group to open.
    let by_file = collapse_all_groups(&set_grouping(&queue(&rows), vec![ColumnId("file")]));
    let plan = plan_reach(&by_file, &target);
    assert!(
        matches!(&plan, Reach::NeedsExpand(g) if g.len() == 1),
        "{plan:?}"
    );
    assert_eq!(visible(&open(by_file, &plan)), vec![target.clone()]);
    // Ungrouped: nothing hides it.
    assert_eq!(plan_reach(&queue(&rows), &target), Reach::Visible);
    // A grouping column this code cannot read a value from fails loud, not silent.
    let odd = set_grouping(&queue(&rows), vec![ColumnId("no-such-column")]);
    let plan = plan_reach(&odd, &target);
    assert_eq!(plan, Reach::Unresolvable);
    assert!(plan.problem().unwrap().contains("Could not open the group"));
}

#[test]
fn a_finding_that_left_the_table_or_is_filtered_out_is_refused_with_a_message() {
    let rows = vec![finding("R-A", "a.rs", 10), finding("R-B", "b.rs", 20)];
    let state = queue(&rows);
    let gone_id = state.rows[0].0;
    let key_a = finding_key(&rows[0]);
    let gone = remove_rows(&state, &[gone_id]);
    let plan = plan_reach(&gone, &key_a);
    assert_eq!(plan, Reach::Gone);
    assert_eq!(plan.problem(), Some(GONE_PROBLEM));
    // Filtered by a column filter: still a row, not on screen.
    let filtered = set_filter(
        &state,
        ColumnId("type"),
        Some(FilterValue::Text("R-B".into())),
    );
    let plan = plan_reach(&filtered, &key_a);
    assert_eq!(plan, Reach::Filtered);
    assert_eq!(plan.problem(), Some("That finding is hidden by a filter"));
    assert_eq!(
        plan_reach(&filtered, &finding_key(&rows[1])),
        Reach::Visible
    );
    assert!(Reach::Visible.problem().is_none());
}

/// The review's sequence on the real table state: open on A, go-to-line (history), `]` to B,
/// `[` to A, `c` on A (A leaves the table), Backspace. The history names A, which is gone, so
/// the viewer must not move the cursor (a cursor aimed at it clamps to row 0, silently).
#[test]
fn backspace_to_a_finding_that_left_the_table_is_refused_and_the_cursor_stays() {
    use camerata_ui_core::viewer::{
        advance_after_disposition, file_findings, finish_disposition, step_in_file,
    };
    let rows = vec![
        finding("R-A", "a.rs", 10),
        finding("R-A", "a.rs", 40),
        finding("R-Z", "z.rs", 1),
    ];
    let (a, b) = (finding_key(&rows[0]), finding_key(&rows[1]));
    let mut state = queue(&rows);
    let nav = |s: &TableState<FindingView>| -> HashSet<String> {
        navigable_keys(&chorale_core::filtered_sorted_rows(s))
    };
    let none = HashMap::<String, Disposition>::new();

    let mut history = Vec::new();
    push_history(
        &mut history,
        HistoryEntry {
            key: a.clone(),
            path: "a.rs".into(),
            line: 10,
        },
    );
    let items = file_findings(&rows, &none, "me/api", "a.rs", &nav(&state));
    let FileStep::Move(to_b) = step_in_file(&items, &a, camerata_ui_core::triage::FocusMove::Down)
    else {
        panic!()
    };
    assert_eq!(to_b, b);
    assert_eq!(plan_reach(&state, &to_b), Reach::Visible);
    let FileStep::Move(to_a) = step_in_file(&items, &b, camerata_ui_core::triage::FocusMove::Up)
    else {
        panic!()
    };
    assert_eq!(to_a, a);
    // `c` on A: it landed, the viewer advances to B, and A is gone from the table.
    let target = advance_after_disposition(&items, &a);
    state = remove_rows(&state, &[state.rows[0].0]);
    let outcome = finish_disposition(true, target);
    assert_eq!(outcome.goto.as_deref(), Some(b.as_str()));
    assert_eq!(plan_reach(&state, &b), Reach::Visible);
    // Backspace: the entry is for A, not the finding on screen (B).
    let BackStep::Finding(back_to) = back_step(&mut history, &b, "a.rs") else {
        panic!()
    };
    assert_eq!(back_to, a);
    assert_eq!(plan_reach(&state, &back_to).problem(), Some(GONE_PROBLEM));
}
