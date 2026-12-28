//! #757: the whole app, clicked through. The smoke test opens the Projects home, opens the seeded
//! project, clicks every nav tab and sees each screen, then starts a zero-token inspection with
//! **Start inspection** and lands on Review.
//!
//! The screens are [`Screen`] values: a story that adds a screen adds its own beside its test, the
//! way `story_extension.rs` does.

use std::sync::atomic::Ordering;

use serde_json::json;

use super::support::{post_json, Screen, Seed, Stack};

pub use super::support::{INSPECTION, RULES};

pub const GOVERNED_DEVELOPMENT: Screen = Screen {
    tab: "Governed Development",
    shows: (".govdev-nav-top-title", "Issue Management"),
    boot_reads: &["/api/uows", "/api/clarifications"],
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

    // The search box over the list (#1252): part of the name leaves the one card, and a name nobody
    // has leaves the sentence and the way back.
    let box_ = "[data-control='project-search']";
    stack.type_into(box_, "", "nobody");
    stack.wait_text(".pg-no-match", "No projects match \"nobody\".");
    stack.click("[data-control='project-search-clear']", "Clear search");
    stack.wait_for(
        "the box empty, with the keyboard in it",
        "document.activeElement?.id === 'project-search' && document.activeElement.value === ''",
    );
    stack.type_into(box_, "", " acme po");
    stack.wait_for("the one card", "T.count('.pg-card') === 1");
    stack.wait_text(".pg-count", "project");

    // The seeded project opens on its Inspection tab (nothing is onboarded yet).
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_for_consoles(&IN_PROJECT.map(|s| s.tab));

    // Every in-project tab, each to its own screen. Inspection is already showing (a tab that is
    // showing reads nothing again), so it is clicked last, where the inspection starts.
    for screen in IN_PROJECT[1..].iter().chain([&INSPECTION]) {
        stack.open_screen(screen);
        stack.wait_screen_name(screen.tab);
    }

    // Start an inspection on the seeded repository, as a person does: browse to its folder (the
    // folder picker answers with the seed's clone), propose rules, inspect, read the pre-flight
    // and press Start.
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
    let before_start = stack.mark();
    stack.press_start();

    // The run ends on the results, and Review opens the review shell on what it found.
    stack.open_review();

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
