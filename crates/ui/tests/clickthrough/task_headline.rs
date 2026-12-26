//! #703: the review screen's headline counts Tasks, as the client package does.
//!
//! The client package's top level is Tasks (#690): the PDF summary, the Start here sheet and
//! `csv/tickets.csv`. The app's review strip counted Fixes. It now states the Tasks by severity
//! and the Fixes they cover, from the server's own counts, above every lane.

use super::support::{self, Seed, Stack};
use camerata_api_types::review_view::ReviewShellView;

/// The shell the server returns, read directly: what the strip must say is worked out from it.
fn server_shell(stack: &Stack) -> ReviewShellView {
    let json = support::get_json(&format!("{}/review", stack.api));
    serde_json::from_value(json).expect("the review shell")
}

/// The Tasks span of the strip, as the person sees it.
fn headline(stack: &Stack) -> String {
    stack.js_string("(document.querySelector('.strip-tasks')||{innerText:''}).innerText.trim()")
}

#[test]
fn the_review_strip_states_the_tasks_the_server_counts_on_every_lane() {
    let stack = Stack::open(Seed::Base);
    let shell = server_shell(&stack);
    assert!(
        shell.tasks.total > 0,
        "anti-vacuity: the seed has Tasks: {:?}",
        shell.tasks
    );
    let want = camerata_ui_core::tree::shell::tasks_text(&shell.tasks, &shell.fixes)
        .expect("a Task to do");
    stack.wait_for(
        "the Tasks headline",
        &format!("T.has('.strip-tasks', {})", support::js_str(&want)),
    );
    assert_eq!(headline(&stack), want);
    assert!(want.contains(" Task"), "{want}");
    let strip = stack.text(".review-strip");
    assert!(
        !strip.contains("Fixes to do"),
        "the strip counts Fixes: {strip}"
    );

    // The headline sits above the table, so its filters and the settings keep it.
    stack.click(support::ESCALATED_CHIP, "");
    stack.wait_for(
        "the escalation line",
        "T.count('[data-control=\"escalation-bar\"]') === 1",
    );
    assert_eq!(headline(&stack), want, "with the Escalated filter on");
    stack.engine_check(true);
    stack.wait_text(
        &format!("{}[aria-pressed='true']", support::ENGINE_CHIP),
        "",
    );
    assert_eq!(headline(&stack), want, "with the Engine Check cards");
    stack.open_review_settings();
    stack.wait_for("the settings", "T.count('#rs-rate') === 1");
    assert_eq!(headline(&stack), want, "with the settings open");
    stack.assert_shell_counts(&stack.strip());
}
