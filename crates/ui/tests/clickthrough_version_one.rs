#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Version 1 as it ships, clicked through on the whole-app harness (#757): every part that is
//! switched off by default is off. The nav holds the tabs of version 1 and no other, each one opens,
//! an inspection runs from its rules to Review, and the server refuses nothing the screens ask for.
//! The other whole-app lanes run with every part on, so they cannot see a screen that calls a part
//! that is off. No model is called.
//!
//! Run it with `scripts/clickthrough.sh`.

// The shared harness: this binary uses part of it, the other lanes use the rest.
#[allow(dead_code)]
#[path = "clickthrough/support.rs"]
mod support;

/// The whole-app server: the router in this process, with the recorded judgments in scope.
#[allow(dead_code)]
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

use support::{Screen, Seed, Stack, INSPECTION};

/// The in-project tabs of version 1, in the nav's order. A screen's reads are those it makes while
/// the other parts are off.
const VERSION_ONE: [Screen; 5] = [
    INSPECTION,
    Screen {
        tab: "Rules",
        shows: (".h1", "Rules"),
        boot_reads: &["/repo-health"],
    },
    Screen {
        tab: "Repository Workspace",
        shows: (".h1", "Repository Workspace"),
        boot_reads: &["/checkout", "/git/log"],
    },
    Screen {
        tab: "Docs",
        shows: (".docs-view", ""),
        boot_reads: &[],
    },
    Screen {
        tab: "Settings",
        shows: (".h1", "Settings"),
        boot_reads: &["/api/credentials"],
    },
];

#[test]
#[serial_test::serial(process_env)]
fn every_screen_of_version_one_opens_and_an_inspection_reaches_review_with_nothing_refused() {
    let _parts = camerata_test_env::EnvGuard::set(app_server::PARTS_AS_SHIPPED_ENV, "1");
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    let expected: Vec<&str> = std::iter::once("\u{2190} Projects")
        .chain(VERSION_ONE.iter().map(|s| s.tab))
        .collect();
    stack.wait_reads(
        "the nav's tabs, in order",
        "T.all('.cockpit-nav-tab').map(e => e.textContent.trim()).join('|')",
        expected.join("|"),
    );

    // Inspection is showing already, so it is opened last, where the inspection starts.
    for screen in VERSION_ONE[1..].iter().chain([&INSPECTION]) {
        stack.open_screen(screen);
    }

    stack.propose_rules();
    // read at once: the rules table is there, and these words were drawn in the same step
    let page = stack.page_text();
    for gone in ["wire CI rules into CI", "governance PR"] {
        assert!(!page.contains(gone), "{gone:?} is on the page: {page}");
    }
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.press_start();
    stack.open_review();

    let refused = stack.app_server().screen.forbidden();
    assert!(refused.is_empty(), "the server refused: {refused:?}");
    // read at once: the server's record above holds every refusal; this adds what the app said
    let errors = stack.error_toasts();
    assert!(errors.is_empty(), "the app said: {}", errors.join(" | "));
    stack.assert_no_model_calls();

    // The control: the server does refuse a part that is off, and the record above shows it.
    let units = "/api/uows";
    let _ = support::try_get_json(&format!("{}{units}", stack.server));
    let refused = stack.app_server().screen.forbidden();
    assert_eq!(refused, [format!("GET {units}")]);
}
