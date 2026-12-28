//! The run's one Chrome can fail and the run goes on (#1105): if it crashes, hangs or loses its
//! browser link, the next stack gets a new one and the report names the test that last had a page
//! in the old one; a browser context a test left open (its disposal failed) is cleared before the
//! next stack makes its own, because its page could reach a later test's server on a reused port.

use crate::support::{
    keeping_this_chrome, kill_9, replacing_chrome, serial, shared_chrome, Seed, Stack,
};

#[test]
#[serial_test::serial(process_env)]
fn a_chrome_killed_mid_run_is_replaced_and_the_next_stack_opens() {
    // No test that needs the run's Chrome to stay the same one is running while this one kills it.
    let _replacing = replacing_chrome();
    let first = Stack::open(Seed::Base);
    let old = shared_chrome();
    let old_pid = old.pid();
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
        old_pid,
        "the next stack opened in the Chrome that was killed"
    );
    assert_eq!(
        new.open_contexts(),
        vec![second.browser_context().to_string()],
        "the new Chrome holds the second test's context and nothing else"
    );
}

/// What `call` says when it fails.
fn failure_of(call: impl FnOnce()) -> String {
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(call))
        .expect_err("a call to the page of a dead Chrome fails");
    *failed.downcast::<String>().expect("it says why")
}

/// The connection of a Chrome that dies closes a few milliseconds before its process can be
/// collected: asked at once, it was still "running".
#[test]
#[serial_test::serial(process_env)]
fn a_page_whose_chrome_died_fails_naming_the_signal() {
    let _replacing = replacing_chrome();
    let stack = Stack::open(Seed::Base);
    kill_9(shared_chrome().pid());
    // The first failure after the kill: the later ones have had more time.
    let script = failure_of(|| {
        for _ in 0..10_000 {
            stack.js("1 + 1");
        }
    });
    assert!(script.contains("JS failed"), "{script}");
    assert!(script.contains("it has ended: signal: 9"), "{script}");
    let key = failure_of(|| stack.key("Enter"));
    assert!(key.contains("pressing Enter failed"), "{key}");
    assert!(key.contains("it has ended: signal: 9"), "{key}");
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

/// Block or unblock SIGCHLD in this thread.
#[cfg(target_os = "linux")]
fn sigchld(how: nix::sys::signal::SigmaskHow) {
    let mut child_ends = nix::sys::signal::SigSet::empty();
    child_ends.add(nix::sys::signal::Signal::SIGCHLD);
    child_ends
        .thread_swap_mask(how)
        .expect("this thread's signals are set");
}

#[cfg(target_os = "linux")]
const PROCESSES_END: &str = "shared_chrome::processes_end_beside_an_open_chrome";

/// The half that [`the_connection_of_the_pages_outlives_processes_that_end`] runs in a program of
/// its own. In a run of all the tests the runner's idle main thread is woken in place of the
/// client's, and this proves little.
#[cfg(target_os = "linux")]
#[test]
#[serial_test::serial(process_env)]
fn processes_end_beside_an_open_chrome() {
    use nix::sys::signal::SigmaskHow;
    let _same_chrome = keeping_this_chrome();
    let _one_at_a_time = serial();
    // Chrome and its client start in a thread with nothing blocked, as in every other test.
    sigchld(SigmaskHow::SIG_UNBLOCK);
    let chrome = shared_chrome();
    sigchld(SigmaskHow::SIG_BLOCK);
    // The client reads for a tenth of a second, then rests as long: one of so many hits a read.
    let answered = (0..60).try_for_each(|_| {
        // not a Camerata binary: a program that ends by itself.
        std::process::Command::new("sleep")
            .arg("0.02")
            .status()
            .map_err(|e| format!("a process that ends: {e}"))?;
        chrome.answers_the_pages_client()
    });
    sigchld(SigmaskHow::SIG_UNBLOCK);
    assert_eq!(answered, Ok(()), "Chrome's connection was closed");
}

/// A process that ends tells its parent with SIGCHLD. While the thread that started it and the
/// main thread have their signals blocked, as every start of a process or a thread does for a
/// moment, Linux wakes another thread of the program for it, and that thread's read with a time
/// limit is cut short. The DevTools client took that for the end of its connection and closed it:
/// a page "went away" in a Chrome that was up and well (see `common/chrome_process.rs`).
#[cfg(target_os = "linux")]
#[test]
#[serial_test::serial(process_env)]
fn the_connection_of_the_pages_outlives_processes_that_end() {
    use nix::sys::signal::SigmaskHow;
    let _turn = serial();
    // The other program begins with what is blocked here: so is its main thread.
    sigchld(SigmaskHow::SIG_BLOCK);
    let out = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        // No test downloads (#587): every spawn that may be a Camerata binary runs offline.
        .env("CAMERATA_OFFLINE", "1")
        .args(["--exact", PROCESSES_END, "--test-threads=1"])
        .output();
    sigchld(SigmaskHow::SIG_UNBLOCK);
    let said = String::from_utf8_lossy(&out.expect("the child test run starts").stdout).to_string();
    assert!(said.contains("1 passed"), "{said}");
}
