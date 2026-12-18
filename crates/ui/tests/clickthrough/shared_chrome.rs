//! The run's one Chrome can fail and the run goes on (#1105): if it crashes, hangs or loses its
//! browser link, the next stack gets a new one and the report names the test that last had a page
//! in the old one; a browser context a test left open (its disposal failed) is cleared before the
//! next stack makes its own, because its page could reach a later test's server on a reused port.

use crate::support::watchdog::kill_9;
use crate::support::{keeping_this_chrome, replacing_chrome, serial, shared_chrome, Seed, Stack};

#[test]
#[serial_test::serial(process_env)]
fn a_chrome_killed_mid_run_is_replaced_and_the_next_stack_opens() {
    // No test that needs the run's Chrome to stay the same one is running while this one kills it.
    let _replacing = replacing_chrome();
    let first = Stack::open(Seed::Base);
    let old = shared_chrome();
    let old_pid = old.pid().expect("Chrome's process id");
    kill_9(old_pid);
    // The first test ends as one does after a Chrome that died under it: its page and its
    // context cannot be closed any more, and saying so is all that is left to do.
    drop(first);

    let second = Stack::open(Seed::Base);
    second.wait_for(
        "the new Chrome's page to show the app",
        "document.readyState === 'complete' && document.body.children.length > 0",
    );
    let new = shared_chrome();
    assert_ne!(
        new.pid(),
        Some(old_pid),
        "the next stack opened in the Chrome that was killed"
    );
    assert_eq!(
        new.open_contexts(),
        vec![second.browser_context().to_string()],
        "the new Chrome holds the second test's context and nothing else"
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_context_left_open_is_cleared_before_the_next_stack_gets_its_own() {
    let _same_chrome = keeping_this_chrome();
    // Opening a page is done one test at a time: this does it under the same lock a stack has.
    let left = {
        let _one_at_a_time = serial();
        let left = shared_chrome().leave_a_page_open();
        assert!(
            shared_chrome().open_contexts().contains(&left),
            "the test's own setup: a context is open and nothing disposes of it"
        );
        left
    };

    let next = Stack::open(Seed::Base);
    assert_ne!(next.browser_context(), left);
    assert_eq!(
        shared_chrome().open_contexts(),
        vec![next.browser_context().to_string()],
        "the context an earlier test left open is still there beside the next stack's own"
    );
}
