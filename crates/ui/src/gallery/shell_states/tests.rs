use super::*;
use crate::style::GLOBAL_CSS;
use camerata_ui_core::tree::shell::NO_INSPECTION;

fn page(id: &str) -> String {
    render(id).replace(GLOBAL_CSS, "")
}

#[test]
fn every_shell_state_renders_with_no_em_dash_and_no_raw_nul() {
    for (id, render) in states() {
        let html = render().replace(GLOBAL_CSS, "");
        assert!(!html.contains('\u{2014}'), "{id}");
        assert!(!html.contains('\0'), "{id}");
        assert!(html.contains("review-shell"), "{id}");
    }
    assert_eq!(states().len(), 4);
}

#[test]
fn shell_empty_says_there_is_no_inspection_and_has_no_strip() {
    let html = page("shell/empty");
    assert!(html.contains(NO_INSPECTION), "{html}");
    // The line keeps its place for the gear alone; it says no number.
    assert!(!html.contains("progress-counts"), "{html}");
    assert!(
        html.contains("data-control=\"review-settings\""),
        "the settings can be opened before the first inspection: {html}"
    );
}

#[test]
fn shell_loading_says_so_and_has_no_tabs() {
    let html = page("shell/loading");
    assert!(html.contains("Loading the review"));
    assert!(!html.contains("role=\"tab\""), "{html}");
}

#[test]
fn shell_error_shows_the_servers_reason_and_a_retry() {
    let html = page("shell/error");
    assert!(html.contains("review-banner"));
    assert!(html.contains("did not answer at 127.0.0.1:8787"), "{html}");
    assert!(html.contains("Retry"));
    assert!(html.contains("role=\"alert\""));
}

#[test]
fn shell_held_count_draws_held_in_red_and_has_a_gear_for_the_settings_and_no_lane_tabs() {
    let ds = camerata_ui_core::test_support::review_fixtures::dataset_base();
    let html = page("shell/held-count");
    // #1592: the lanes are filters of the one table, and the settings open from the gear.
    assert!(!html.contains("review-lane-"), "{html}");
    assert!(!html.contains("role=\"tab\""), "{html}");
    assert_eq!(html.matches("data-control=\"review-settings\"").count(), 1);
    assert!(ds.shell.counts.held > 0, "the fixture holds rows");
    assert!(
        html.contains(&format!("strip-held\">Held {}<", ds.shell.counts.held)),
        "{html}"
    );
    assert!(html.contains("Undecided "), "the Queue's own strip words");
}

#[test]
fn shell_strip_states_the_tasks_the_report_states() {
    // #703: the client package's top level is Tasks, so the app's headline is too. It says how
    // many Fixes they cover, as the report's headline does, and never counts Fixes alone.
    let ds = camerata_ui_core::test_support::review_fixtures::dataset_base();
    assert_eq!(ds.shell.fixes.to_do, 3, "the fixture has Fixes");
    assert_eq!(ds.shell.tasks.total, 2, "fewer Tasks than Fixes");
    let html = page("shell/held-count");
    assert!(
        html.contains("strip-tasks\">2 Tasks to do: 1 critical and 1 high, covering 3 Fixes<"),
        "{html}"
    );
    assert!(
        !html.contains("Fixes to do"),
        "the Fixes are not the headline: {html}"
    );
}

#[test]
fn the_tasks_text_is_plain_and_absent_when_no_task_is_to_do() {
    use camerata_api_types::review_view::{FixHeadline, TaskHeadline};
    use camerata_ui_core::tree::shell::tasks_text;
    assert_eq!(
        tasks_text(&TaskHeadline::default(), &FixHeadline::default()),
        None
    );
    let one = TaskHeadline {
        total: 1,
        critical: 1,
        ..TaskHeadline::default()
    };
    let fixes = FixHeadline {
        to_do: 1,
        critical: 1,
        ..FixHeadline::default()
    };
    assert_eq!(
        tasks_text(&one, &fixes).as_deref(),
        Some("1 Task to do: 1 critical, covering 1 Fix")
    );
    let many = TaskHeadline {
        total: 1_204,
        critical: 4,
        high: 200,
        medium: 1_000,
        low: 0,
    };
    let covered = FixHeadline {
        to_do: 1_810,
        ..FixHeadline::default()
    };
    assert_eq!(
        tasks_text(&many, &covered).as_deref(),
        Some("1,204 Tasks to do: 4 critical, 200 high and 1,000 medium, covering 1,810 Fixes")
    );
}
