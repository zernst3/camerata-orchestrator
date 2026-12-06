//! #757: the whole app, clicked through. The smoke test opens the Projects home, opens the seeded
//! project, clicks every nav tab and sees each screen, then starts a zero-token inspection with
//! **Start inspection** and lands on Review.
//!
//! The screens are [`Screen`] values: a story that adds a screen adds its own beside its test, the
//! way `story_extension.rs` does.

use std::sync::atomic::Ordering;

use serde_json::json;

use super::support::{post_json, Screen, Seed, Stack};

/// The Inspection tab: the setup screen of an inspection, where a project with nothing onboarded
/// lands.
pub const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

pub const GOVERNED_DEVELOPMENT: Screen = Screen {
    tab: "Governed Development",
    shows: (".govdev-nav-top-title", "Issue Management"),
    boot_reads: &["/api/uows", "/api/clarifications"],
};

pub const RULES: Screen = Screen {
    tab: "Rules",
    shows: (".h1", "Rules"),
    boot_reads: &["/rule-drift", "/repo-health"],
};

pub const ROUTINES: Screen = Screen {
    tab: "Routines",
    shows: (".h1", "Routines"),
    boot_reads: &["/api/routines", "/api/routines/templates"],
};

pub const WORKSPACE: Screen = Screen {
    tab: "Repository Workspace",
    shows: (".h1", "Repository Workspace"),
    boot_reads: &["/checkout", "/git/log"],
};

pub const DESIGN_CANVAS: Screen = Screen {
    tab: "Design Canvas",
    shows: (".design-tree-head .section-label", "Design Tree"),
    boot_reads: &["/designs", "/hierarchy"],
};

pub const DOCS: Screen = Screen {
    tab: "Docs",
    shows: (".docs-view", ""),
    boot_reads: &[],
};

pub const SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".h1", "Settings"),
    boot_reads: &["/api/credentials", "/process-rule-config", "/ruleset"],
};

/// Every in-project tab of the real `CockpitNav`, in its order.
pub const IN_PROJECT: [Screen; 8] = [
    INSPECTION,
    GOVERNED_DEVELOPMENT,
    RULES,
    ROUTINES,
    WORKSPACE,
    DESIGN_CANVAS,
    DOCS,
    SETTINGS,
];

#[test]
fn the_whole_app_opens_every_tab_and_a_zero_token_inspection_lands_on_review() {
    // Projects: the whole app opens on the Projects home, with the seeded project listed.
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");

    // The seeded project opens on its Inspection tab (nothing is onboarded yet).
    stack.open_project("Acme Portal", &INSPECTION);
    let tabs =
        stack.js_string("T.all('.cockpit-nav-tab').map(e => e.textContent.trim()).join('|')");
    let expected: Vec<&str> = std::iter::once("\u{2190} Projects")
        .chain(IN_PROJECT.iter().map(|s| s.tab))
        .collect();
    assert_eq!(tabs, expected.join("|"), "the nav's tabs, in order");

    // Every in-project tab, each to its own screen. Inspection is already showing (a tab that is
    // showing reads nothing again), so it is clicked last, where the inspection starts.
    for screen in IN_PROJECT[1..].iter().chain([&INSPECTION]) {
        stack.open_screen(screen);
        assert_eq!(
            stack.text(".cockpit-nav-tab.on").trim(),
            screen.tab,
            "the {:?} tab is the one lit",
            screen.tab
        );
    }

    // Start an inspection on the seeded repository, as a person does: browse to its folder (the
    // folder picker answers with the seed's clone), propose rules, inspect, read the pre-flight
    // and press Start.
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
    let before_start = stack.mark();
    stack.click("#preflight-start", "Start inspection");

    // The run ends on the results, and Review opens the review shell on what it found.
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.settle(before_start, &["/review/tree"]);

    let started: Vec<_> = stack
        .requests_since(before_start)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/onboard/audit/start")
        .collect();
    assert_eq!(started.len(), 1, "one inspection was started by the click");
    // The recorded judgments answered the inspection's model passes, and no model was called.
    let server = stack.app_server();
    assert!(
        server.finder.turns.load(Ordering::SeqCst) > 0
            && !server
                .batches
                .accepted
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty(),
        "the recorded judgments did not answer the finder and the batch passes: the inspection ran \
         on something else"
    );
    stack.assert_no_model_calls();
}

#[test]
#[should_panic(expected = "a model provider was asked for something")]
fn the_no_model_call_check_fails_when_the_app_reaches_a_provider() {
    let stack = Stack::open_app(Seed::Inspect);
    // The Refresh models button beside the Anthropic key reads the provider's model list: a real
    // call to the provider, made with the seed's made-up key. The harness's proxy refuses it, so
    // nothing reaches the usage meter, and the check must still fail.
    let (status, body) = post_json(
        &format!("{}/api/models/registry/refresh/anthropic", stack.server),
        &json!({}),
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"attempted\":true"), "{body}");
    stack.assert_no_model_calls();
}
