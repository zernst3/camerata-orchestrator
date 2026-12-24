//! #1193, step A2: create the project, from the Projects home, brownfield, with client engagement
//! on by default.
//!
//! The operator opens the app on the Projects home, types a name, presses **Create & open**, and
//! lands on the Inspection screen of the new project with the brownfield path chosen and Client
//! engagement ticked. Back on the Projects home the new project is listed, with no repository and
//! nothing onboarded yet. The server holds the same: a project with client engagement on.

use serde_json::Value;

use crate::full_app::INSPECTION;
use crate::support::{get_json, js_str, Seed, Stack};

const NAME: &str = "Example Client Ltd inspection";

/// The project of that name, as the server lists it.
fn listed(stack: &Stack) -> Option<Value> {
    get_json(&format!("{}/api/projects", stack.server))
        .as_array()
        .and_then(|all| all.iter().find(|p| p["name"] == NAME).cloned())
}

#[test]
fn a_new_project_opens_on_the_brownfield_inspection_with_client_engagement_on() {
    let stack = Stack::open_app(Seed::Inspect);
    // Only the seeded project is listed; the new one is not there yet.
    stack.wait_text(".pg-card-name", "Acme Portal");
    assert!(listed(&stack).is_none(), "no project named {NAME} yet");
    assert!(
        stack.page_text().contains("Create a project"),
        "the Projects home offers Create a project"
    );

    // Type the name and press Create & open: the new project opens on its Inspection screen.
    stack.create_project(NAME, &INSPECTION);
    assert_eq!(
        stack.text(".cockpit-nav-tab.on").trim(),
        "Inspection",
        "the new project lands on the Inspection tab"
    );

    // Brownfield is the path chosen: an existing repository is what is asked for.
    assert!(
        stack.js_bool("T.has('.onboard-path.on .onboard-path-h', 'Brownfield')"),
        "the Brownfield path is the one chosen"
    );
    assert!(
        !stack.js_bool("T.has('.onboard-path.on .onboard-path-h', 'Greenfield')"),
        "the Greenfield path is not"
    );
    assert!(
        stack.text(".onboard-repos-empty").contains("No repos yet"),
        "the new project has no repository: {}",
        stack.text(".onboard-repos-empty")
    );

    // Client engagement is ticked, and the line beside it says what that means.
    stack.wait_for(
        "the Inspection settings to load",
        "!!document.querySelector('#client-engagement-toggle')",
    );
    assert!(
        stack.js_bool("document.querySelector('#client-engagement-toggle').checked"),
        "Client engagement is on by default for a new project"
    );
    assert!(
        stack
            .text(".client-engagement-editor")
            .contains("On. Client work runs only on the Anthropic API with Claude models"),
        "the engagement line says it is on: {}",
        stack.text(".client-engagement-editor")
    );

    // The client name is blank, and the screen says it is required before export.
    assert!(
        stack
            .text(".inspection-client-row")
            .contains("Required before export"),
        "a new project's blank client name says it is required before export: {}",
        stack.text(".inspection-client-row")
    );

    // The server holds the same project: client engagement on, nothing linked.
    let project = listed(&stack).expect("the server lists the new project");
    assert_eq!(project["client_engagement"], true, "{project}");
    assert_eq!(project["repos"], serde_json::json!([]), "{project}");
    let id = project["id"].as_str().expect("an id").to_string();
    assert_ne!(id, stack.project, "it is a project of its own");

    // Back to the Projects home: both projects are listed, the new one with no repository and
    // nothing onboarded.
    stack.click(".cockpit-nav-tab.back", "Projects");
    stack.wait_text(".project-gate .h1", "Your projects");
    stack.wait_for(
        "the new project's card",
        &format!("T.has('.pg-card', {})", js_str(NAME)),
    );
    let card = stack.js_string(&format!(
        "(T.find('.pg-card', {}) || {{ textContent: '' }}).textContent",
        js_str(NAME)
    ));
    assert!(
        card.contains("0 repo(s)") && card.to_lowercase().contains("not yet onboarded"),
        "the new project's card shows no repository and nothing onboarded: {card}"
    );
    assert!(
        stack.page_text().contains("Acme Portal"),
        "the seeded project is still listed"
    );
    stack.assert_no_model_calls();
}
