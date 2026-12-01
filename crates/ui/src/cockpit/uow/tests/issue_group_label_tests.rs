//! Tests for the work-item issue group label.

use super::{issue_group_label, WorkItem};

fn wi(number: u64, title: &str) -> WorkItem {
    WorkItem {
        id: format!("github:o/r#{number}"),
        provider: "github".to_string(),
        repo: "o/r".to_string(),
        number,
        title: title.to_string(),
        body: String::new(),
        state: "open".to_string(),
        url: String::new(),
        labels: vec![],
        parent_number: None,
        assignees: vec![],
        updated_at: String::new(),
    }
}

#[test]
fn formats_number_and_title() {
    assert_eq!(
        issue_group_label(&wi(42, "Add CSV export")),
        "#42: Add CSV export"
    );
}

#[test]
fn empty_title_still_renders_number_prefix() {
    assert_eq!(issue_group_label(&wi(7, "")), "#7: ");
}
