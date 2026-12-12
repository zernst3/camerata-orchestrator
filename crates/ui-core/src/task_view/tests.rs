//! #936: the By Task view's grouping, headers and the rows in no Task.

use super::*;
use camerata_api_types::review_view::{ReviewTask, ReviewTasksView};

fn finding(rule: &str, sev: &str, path: &str, line: usize) -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "acme/portal", "path": path, "line": line, "rule_id": rule, "severity": sev,
        "snippet": format!("{rule}-{path}-{line}"), "detail": "d", "status": "active",
        "kind": "defect"
    }))
    .expect("fixture")
}

fn task(id: &str, title: &str, severity: &str, rows: &[&FindingView]) -> ReviewTask {
    ReviewTask {
        id: id.to_string(),
        title: title.to_string(),
        severity: severity.to_string(),
        rows: rows.iter().map(|f| finding_key(f)).collect(),
    }
}

/// Five rows: two in the dependency Task, one in the secrets Task, two in no Task. The Tasks are
/// listed secrets first, as the client package orders them.
fn sample() -> (Vec<FindingView>, TaskIndex) {
    let rows = vec![
        finding("DEP-1", "medium", "Cargo.lock", 1),
        finding("STYLE-1", "low", "src/a.rs", 3),
        finding("SEC-1", "critical", "src/key.rs", 9),
        finding("DEP-1", "high", "Cargo.lock", 2),
        finding("CONV-1", "medium", "src/b.rs", 4),
    ];
    let view = ReviewTasksView {
        tasks: vec![
            task("t-sec", "Remove the hardcoded key", "critical", &[&rows[2]]),
            task(
                "t-dep",
                "Upgrade dependencies in acme/portal",
                "high",
                &[&rows[0], &rows[3]],
            ),
            // A Task with no row in this table: no group for it.
            task(
                "t-other",
                "Apply the eslint configuration with auto-fix in acme/web",
                "low",
                &[],
            ),
        ],
    };
    (rows, TaskIndex::of(view))
}

fn titles(groups: &[TaskGroup]) -> Vec<&str> {
    groups.iter().map(|g| g.title.as_str()).collect()
}

#[test]
fn rows_are_grouped_under_their_task_in_the_client_package_order() {
    let (rows, index) = sample();
    let groups = task_groups(&index, &rows);
    assert_eq!(
        titles(&groups),
        vec![
            "Remove the hardcoded key",
            "Upgrade dependencies in acme/portal",
            NO_TASK_TITLE
        ]
    );
    assert_eq!(
        groups.iter().map(|g| g.rows).collect::<Vec<_>>(),
        vec![1, 2, 2]
    );
    // Every row is in exactly one group.
    assert_eq!(groups.iter().map(|g| g.rows).sum::<usize>(), rows.len());
}

#[test]
fn the_rows_are_ordered_task_by_task_and_keep_their_order_inside_a_task() {
    let (rows, index) = sample();
    let ordered = order_by_task(&index, rows.iter().cloned().enumerate().collect());
    let at: Vec<usize> = ordered.iter().map(|(i, _)| *i).collect();
    // Secrets Task, then the dependency Task's two rows in their given order, then no Task.
    assert_eq!(at, vec![2, 0, 3, 1, 4]);
    // The order the groups appear in is the order of the rows (chorale builds a group at its
    // first row), so the group keys follow the same order.
    let mut seen: Vec<String> = Vec::new();
    for (_, f) in &ordered {
        let key = index.cell(f);
        if seen.last() != Some(&key) {
            assert!(!seen.contains(&key), "a group is split: {key}");
            seen.push(key);
        }
    }
    let keys: Vec<String> = task_groups(&index, &rows)
        .into_iter()
        .map(|g| g.key)
        .collect();
    assert_eq!(seen, keys);
}

#[test]
fn the_task_column_value_sorts_in_task_order_with_no_task_last() {
    let (rows, index) = sample();
    let mut values: Vec<String> = rows.iter().map(|f| index.cell(f)).collect();
    values.sort();
    values.dedup();
    let keys: Vec<String> = task_groups(&index, &rows)
        .into_iter()
        .map(|g| g.key)
        .collect();
    assert_eq!(values, keys, "a sort on the column gives the By Task order");
}

#[test]
fn two_tasks_with_one_title_are_two_groups() {
    let rows = vec![
        finding("R-1", "high", "src/a.rs", 1),
        finding("R-2", "low", "src/b.rs", 2),
    ];
    let index = TaskIndex::of(ReviewTasksView {
        tasks: vec![
            task("a", "Validate the input", "high", &[&rows[0]]),
            task("b", "Validate the input", "low", &[&rows[1]]),
        ],
    });
    let groups = task_groups(&index, &rows);
    assert_eq!(groups.len(), 2);
    assert_ne!(groups[0].key, groups[1].key);
    assert_eq!(index.title_of(&rows[1]), "Validate the input");
}

#[test]
fn the_header_states_the_title_the_highest_severity_and_the_count() {
    let (rows, index) = sample();
    let groups = task_groups(&index, &rows);
    assert_eq!(groups.len(), 3, "two Tasks and the No Task group");
    // The dependency Task's rows are medium and high; the Task is high, as the package prints.
    let dep = &groups[1];
    assert_eq!(dep.severity, "high");
    let header = TaskHeader::of(dep, dep.rows);
    assert_eq!(header.title, "Upgrade dependencies in acme/portal");
    assert_eq!(header.severity, "High");
    assert_eq!(header.count, "2 rows");
    assert_eq!(header.note, "");
    let one = TaskHeader::of(&groups[0], groups[0].rows);
    assert_eq!(
        (one.severity.as_str(), one.count.as_str()),
        ("Critical", "1 row")
    );
    // The table's own count (a column filter can narrow a group) is the one shown.
    assert_eq!(TaskHeader::of(dep, 1).count, "1 row");
}

#[test]
fn rows_with_no_task_are_one_labeled_group_at_the_end() {
    let (rows, index) = sample();
    let groups = task_groups(&index, &rows);
    assert_eq!(groups.len(), 3, "two Tasks and the No Task group");
    let last = groups.last().expect("a group");
    assert!(last.no_task);
    assert_eq!(last.title, NO_TASK_TITLE);
    assert_eq!(groups.iter().filter(|g| g.no_task).count(), 1);
    // Its severity is the highest among its own rows (a low and a medium).
    assert_eq!(last.severity, "medium");
    let header = TaskHeader::of(last, last.rows);
    assert_eq!(header.title, "No Task");
    assert_eq!(header.note, NO_TASK_NOTE);
    assert_eq!(index.title_of(&rows[1]), NO_TASK_TITLE);
    assert_eq!(index.title_of(&rows[2]), "Remove the hardcoded key");
}

#[test]
fn a_table_whose_rows_are_all_in_tasks_has_no_no_task_group() {
    let (rows, index) = sample();
    let in_tasks = vec![rows[0].clone(), rows[2].clone()];
    let groups = task_groups(&index, &in_tasks);
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|g| !g.no_task));
}

#[test]
fn before_the_tasks_are_read_every_row_is_in_one_group_that_says_so() {
    let (rows, _) = sample();
    let index = TaskIndex::default();
    assert!(!index.is_read());
    let groups = task_groups(&index, &rows);
    assert_eq!(titles(&groups), vec![TASKS_NOT_READ_TITLE]);
    assert_eq!(groups[0].rows, rows.len());
    assert!(
        !groups[0].no_task,
        "unread is not the package leaving rows out"
    );
    assert_eq!(index.title_of(&rows[0]), TASK_CELL_NOT_READ);
    assert_eq!(TaskHeader::of(&groups[0], 5).note, "");
}

#[test]
fn a_row_listed_under_two_tasks_is_in_the_first_and_an_unlisted_row_in_none() {
    let rows = [
        finding("R-1", "high", "src/a.rs", 1),
        finding("R-2", "low", "src/b.rs", 2),
    ];
    let index = TaskIndex::of(ReviewTasksView {
        tasks: vec![
            task("a", "First Task", "high", &[&rows[0]]),
            task("b", "Second Task", "low", &[&rows[0]]),
        ],
    });
    assert_eq!(index.task_of(&rows[0]).map(|(at, _)| at), Some(0));
    assert_eq!(index.title_of(&rows[0]), "First Task");
    assert!(index.task_of(&rows[1]).is_none());
    assert_eq!(index.title_of(&rows[1]), NO_TASK_TITLE);
}

#[test]
fn a_failed_read_puts_every_row_in_one_group_that_says_why_and_how_to_retry() {
    let (rows, _) = sample();
    let index = TaskIndex::failed("The server answered 409: Reload.");
    assert_eq!(index.failure(), Some("The server answered 409: Reload."));
    assert!(!index.is_read(), "a failed read is not an answer");
    let groups = task_groups(&index, &rows);
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(
        groups[0].title,
        "Tasks could not be read: The server answered 409: Reload. Press By Task to try again."
    );
    assert!(
        !groups[0].no_task,
        "a failed read is not the package leaving rows out"
    );
    assert_eq!(groups[0].rows, rows.len());
    assert_eq!(index.title_of(&rows[0]), TASK_CELL_FAILED);
    assert_ne!(
        index.cell(&rows[0]),
        TaskIndex::default().cell(&rows[0]),
        "a failed read is its own group, not the unread one"
    );
    // A reason with no full stop of its own gets one; an empty reason still reads as a sentence.
    assert_eq!(
        tasks_failed_title("no server"),
        "Tasks could not be read: no server. Press By Task to try again."
    );
    assert_eq!(
        tasks_failed_title(""),
        "Tasks could not be read. Press By Task to try again."
    );
}

#[test]
fn a_good_read_after_a_failed_one_clears_the_failure() {
    let (rows, index) = sample();
    assert_eq!(index.failure(), None);
    assert_eq!(index.title_of(&rows[2]), "Remove the hardcoded key");
    assert_eq!(TaskIndex::default().failure(), None);
}

#[test]
fn no_dashes_and_no_serial_comma_in_the_words() {
    for text in [
        NO_TASK_TITLE,
        NO_TASK_NOTE,
        TASKS_NOT_READ_TITLE,
        TASK_CELL_NOT_READ,
        TASKS_FAILED_TITLE,
        TASKS_RETRY_HINT,
        TASK_CELL_FAILED,
        &tasks_failed_title("The server could not be reached."),
    ] {
        assert!(
            !text.contains('\u{2014}') && !text.contains('\u{2013}'),
            "{text}"
        );
        assert!(
            !text.contains(", and ") && !text.contains(", or "),
            "{text}"
        );
    }
}
