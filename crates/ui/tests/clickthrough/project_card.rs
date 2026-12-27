//! The Projects screen after an inspection: a project holds no repository and nothing onboarded
//! until its onboarding is completed, and its card still says that it was inspected, with the
//! number of repositories inspected. The way that throws the draft away stands apart from the way
//! on and asks once more.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{get_json, js_str, post_json, Seed, Stack};

const NAME: &str = "Example Client Ltd card";

/// The words of the new project's card.
fn card(stack: &Stack) -> String {
    stack.js_string(&format!(
        "(T.find('.pg-card', {}) || {{ textContent: '' }}).textContent",
        js_str(NAME)
    ))
}

/// Open the app and make a project that is set up as the seed's own one is: the API backend and no
/// client engagement, so Start asks for no spend limit.
fn app_with_a_new_project() -> Stack {
    let stack = Stack::open_app(Seed::Inspect);
    stack.create_project(NAME, &INSPECTION);
    let projects = get_json(&format!("{}/api/projects", stack.server));
    let id = projects
        .as_array()
        .and_then(|all| all.iter().find(|p| p["name"] == NAME))
        .and_then(|p| p["id"].as_str())
        .expect("the new project")
        .to_string();
    for (what, body) in [
        ("backend", json!({ "backend": "api" })),
        ("client-engagement", json!({ "client_engagement": false })),
    ] {
        let url = format!("{}/api/projects/{id}/{what}", stack.server);
        assert_eq!(post_json(&url, &body).0, 200, "{what}");
    }
    stack
}

/// Inspect the open project up to a Start that can be pressed.
fn up_to_start(stack: &Stack) {
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
}

#[test]
fn a_project_whose_inspection_finished_is_shown_as_inspected_with_its_repositories() {
    let stack = app_with_a_new_project();
    stack.reload();
    stack.wait_for(
        "the new project's card before its inspection",
        &format!("T.has('.pg-card', {})", js_str(NAME)),
    );
    stack.wait_for(
        "a new project to be not yet onboarded",
        &format!(
            "/not yet onboarded/i.test(T.find('.pg-card', {}).textContent)",
            js_str(NAME)
        ),
    );
    assert!(card(&stack).contains("0 repo(s)"), "{}", card(&stack));

    // One inspection, to its end.
    stack.open_project(NAME, &INSPECTION);
    up_to_start(&stack);
    stack.start_and_finish();

    // Back on the Projects screen the card says so.
    stack.click(".cockpit-nav-tab.back", "Projects");
    stack.wait_for(
        "the card to say the project was inspected",
        &format!(
            "/inspected/i.test((T.find('.pg-card', {}) || {{ textContent: '' }}).textContent)",
            js_str(NAME)
        ),
    );
    let words = card(&stack);
    assert!(words.contains("1 repo(s)"), "its real number: {words}");
    assert!(
        !words.to_lowercase().contains("not yet onboarded"),
        "{words}"
    );

    // Opening it offers the way on, and Start over apart from it, with a second press before
    // anything is thrown away.
    stack.click_in(".pg-card", NAME, "[data-test='open-project']");
    stack.wait_text(".rule-modal-head", "This project has an inspection");
    let dialog = stack.text(".rule-modal");
    for part in [
        "the rules you ticked",
        "the option you chose for a rule",
        "your own rules that are not saved yet",
        "the time the review timer counted",
        "the decisions that could not be saved yet",
        "Your saved inspections and your saved decisions stay",
    ] {
        assert!(dialog.contains(part), "{part}: {dialog}");
    }
    let apart = "(() => { const a = document.querySelector('[data-test=start-over]')\
                 .getBoundingClientRect(), b = document.querySelector('[data-test=continue-onboarding]')\
                 .getBoundingClientRect(); return b.left - a.right > 40; })()";
    assert!(
        stack.js_bool(apart),
        "Start over stands apart from Continue"
    );
    stack.click("[data-test='start-over']", "Start over");
    stack.wait_text("[data-test='start-over']", "Confirm: clear and start over");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.wait_for_screen(&INSPECTION);
    stack.open_review();
    stack.assert_no_model_calls();
}

/// While an inspection runs, the dialog over the waiting draft says so instead of speaking of an
/// onboarding nobody finished.
#[test]
fn the_dialog_says_that_an_inspection_runs() {
    let stack = app_with_a_new_project();
    stack.reload();
    stack.open_project(NAME, &INSPECTION);
    up_to_start(&stack);
    let held = stack.app_server().finder_gate.hold();
    stack.press_start();
    stack.wait_for(
        "the parts of the running inspection",
        "/^0\\/[1-9][0-9]* passes/.test((document.querySelector('.job-progress-label') || \
         { textContent: '' }).textContent.trim())",
    );
    stack.click(".cockpit-nav-tab.back", "Projects");
    stack.wait_for(
        "the card to say that the inspection runs",
        &format!(
            "/inspection running/i.test((T.find('.pg-card', {}) || {{ textContent: '' }}).textContent)",
            js_str(NAME)
        ),
    );
    stack.click_in(".pg-card", NAME, "[data-test='open-project']");
    stack.wait_text(".rule-modal-head", "An inspection is running");
    let dialog = stack.text(".rule-modal");
    assert!(dialog.contains("running now and goes on"), "{dialog}");
    assert!(!dialog.contains("you didn't finish"), "{dialog}");
    drop(held);
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.wait_for_screen(&INSPECTION);
    stack.open_review();
    stack.assert_no_model_calls();
}
