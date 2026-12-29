//! What opens over the Inspection page and how one gets back (#1520), clicked through in the whole
//! app.

use std::time::Duration;

use super::support::{get_json, js_str, Seed, Stack, INSPECTION, RULES, SETTINGS_SHOW};

const GEAR: &str = "#inspection-settings-gear";
const LIMIT: &str = "#inspection-spend-limit";

fn wait_focus(stack: &Stack, what: &str, selector: &str) {
    stack.wait_for(
        what,
        &format!(
            "document.activeElement === document.querySelector({})",
            js_str(selector)
        ),
    );
}

/// The keyboard alone: Enter opens, Tab stays inside, Esc closes and the way in has the keyboard.
/// Then the ways that lead to one part of the settings.
#[test]
fn overlays_open_and_return_focus() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.wait_for(
        "the gear to be on",
        &format!("document.querySelector('{GEAR}:not([disabled])') !== null"),
    );
    stack.js(&format!("document.querySelector('{GEAR}').focus()"));
    stack.key("Enter");
    stack.wait_settings();
    wait_focus(&stack, "the keyboard in the frame", "#overlay-panel");
    let inside = format!(
        "document.querySelector({}).contains(document.activeElement)",
        js_str(SETTINGS_SHOW)
    );
    // Tab from the last stop comes in again at the first.
    stack.js("document.querySelector('#overlay-back').focus()");
    stack.key("Tab");
    wait_focus(&stack, "Tab to come in again", "#overlay-panel");
    stack.key("Tab");
    stack.wait_for("Tab to stay inside", &inside);
    stack.key("Escape");
    wait_focus(&stack, "Esc to give the keyboard back", GEAR);
    stack.wait_for(
        "the settings closed",
        &format!("T.count({}) === 0", js_str(SETTINGS_SHOW)),
    );
    stack.wait_screen_name("Inspection");

    // The line on the page leads to the choices of this run.
    stack.set_spend_limit("0.01");
    // A start that the limit refuses leads to the limit itself.
    stack.press_inspect();
    stack.click("#preflight-open-setting", "Change the spend limit");
    stack.wait_settings();
    wait_focus(&stack, "the keyboard in the limit", LIMIT);
    stack.close_settings();
    wait_focus(
        &stack,
        "the keyboard back on the link",
        "#preflight-open-setting",
    );
    // With the new limit the pre-flight is an old one, and the link of its refusal goes: the keyboard
    // goes on to **Change** beside the line that says the limit.
    stack.click("#preflight-open-setting", "Change the spend limit");
    stack.wait_settings();
    wait_focus(&stack, "the keyboard in the limit again", LIMIT);
    stack.enter(LIMIT, "40");
    stack.close_settings();
    stack.wait_text(".this-run-line", "spend limit $40");
    stack.wait_text("#preflight-changed", "The spend limit changed.");
    stack.wait_for(
        "the link of the old refusal to go",
        "T.count('#preflight-open-setting') === 0",
    );
    wait_focus(&stack, "the keyboard on the page", "#change-this-run");
    stack.assert_no_model_calls();
}

/// Esc closes the settings from a field, a list and a select as well. What was typed is not lost:
/// the client name is saved, and the limit is the one of the next run.
#[test]
fn esc_closes_the_settings_from_a_field() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    let closed = format!("T.count({}) === 0", js_str(SETTINGS_SHOW));

    stack.open_settings();
    stack.wait_text(SETTINGS_SHOW, "This run");
    stack.enter(LIMIT, "40");
    stack.key("Escape");
    stack.wait_for("Esc in the limit to close", &closed);
    stack.wait_text(".this-run-line", "spend limit $40");

    stack.open_settings();
    stack.enter("#inspection-client-name", "Example Client Ltd");
    stack.key("Escape");
    stack.wait_for("Esc in the client name to close", &closed);
    stack.wait_toast("Client name saved.");
    stack.open_settings();
    stack.wait_reads(
        "the client name to be the new one",
        "document.querySelector('#inspection-client-name').value",
        "Example Client Ltd",
    );

    // A half typed list is there again, and a select has no use for Esc.
    stack.enter("#scan-exclusions-text", "portal/half");
    stack.key("Escape");
    stack.wait_for("Esc in the list to close", &closed);
    // The list is not in use, and the page says so beside the choices of the next run.
    stack.wait_text(
        "[data-control='settings-not-saved']",
        "The settings hold a change that is not saved. It is not in use.",
    );
    stack.open_settings();
    stack.wait_reads(
        "the half typed list",
        "document.querySelector('#scan-exclusions-text').value",
        "portal/half",
    );
    stack.js("document.querySelector('#is-model-finder').focus()");
    stack.key("Escape");
    stack.wait_for("Esc in a select to close", &closed);
    // One press closes one thing: the page is still there.
    stack.wait_screen_name("Inspection");
    stack.assert_no_model_calls();
}

/// A finder that is picked while the server is slow, with the settings closed right after: the
/// server gets it, the line on the page says it, and an inspection asked for meanwhile is planned
/// with it.
#[test]
fn a_finder_picked_just_before_back_is_not_lost() {
    let slow = Duration::from_secs(3);
    let stack = Stack::open_app_holding(Seed::Inspect, "/step-models", slow);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.wait_text(".this-run-line", "every file");
    stack.open_settings();
    let mark = stack.mark();
    stack.js(
        "(() => { const s = document.querySelector('#is-model-finder'); s.value = 'engine'; \
         s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()",
    );
    stack.close_settings();
    let finder = || {
        let all = get_json(&format!("{}/api/projects", stack.server));
        let all = all.as_array().expect("the projects").clone();
        let ours = all.into_iter().find(|p| p["id"] == stack.project.as_str());
        ours.expect("the project")["review"]["finder"].clone()
    };
    assert_eq!(finder(), "agent", "the change is still on its way");
    stack.press_inspect_button();
    stack.wait_text(
        ".this-run-line",
        "only what changed since the last inspection",
    );
    assert_eq!(finder(), "engine");
    stack.wait_text("#inspection-preflight", "Files admitted");
    let sent = stack.requests_since(mark);
    let at = |ending: &str| sent.iter().position(|r| r.path().ends_with(ending));
    let (stored, planned) = (at("/step-models"), at("/plan"));
    assert!(
        stored.is_some() && stored < planned,
        "{stored:?} {planned:?}"
    );
    stack.assert_no_model_calls();
}

/// Marking text with the mouse and letting go outside the frame is no press beside it, and a press
/// beside it still closes the settings.
#[test]
fn a_drag_that_ends_beside_the_settings_leaves_them_open() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_settings();
    wait_focus(&stack, "the keyboard in the frame", "#overlay-panel");
    let at = stack.js_string(
        "(() => { const p = document.querySelector('.nav-overlay-title').getBoundingClientRect(); \
         return [p.left + 20, p.top + p.height / 2].join(' '); })()",
    );
    let at: Vec<f64> = at
        .split(' ')
        .map(|n| n.parse().expect("a number"))
        .collect();
    let beside = (3.0, at[1]);
    // The release lands on the backdrop: the click that follows is the backdrop's.
    stack.js(
        "(() => { window.releases = 0; document.querySelector('.nav-overlay') \
         .addEventListener('click', () => window.releases++); return ''; })()",
    );
    stack.drag((at[0], at[1]), beside);
    stack.wait_for("the click of the release", "window.releases === 1");
    stack.wait_frames(30);
    assert!(
        stack.js_bool(&format!("T.count({}) === 1", js_str(SETTINGS_SHOW))),
        "the settings are still open"
    );
    stack.press_at(beside.0, beside.1);
    stack.wait_for(
        "a press beside the settings to close them",
        &format!("T.count({}) === 0", js_str(SETTINGS_SHOW)),
    );
    stack.assert_no_model_calls();
}

/// The settings fit into the window at both sizes of the plan: nothing scrolls sideways, and the
/// title and **Back** are in sight while the part between them scrolls.
#[test]
fn the_settings_fit_a_large_and_a_small_window() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.wait_for("the messages to go", "T.count('.toast-close') === 0");
    for (width, height) in [(1440, 900), (1000, 800)] {
        stack.set_window(width, height);
        stack.open_settings();
        stack.wait_text(SETTINGS_SHOW, "This run");
        wait_focus(&stack, "the keyboard in the frame", "#overlay-panel");
        let outside = stack.js_string(
            "['#overlay-panel', '.nav-overlay-title', '#overlay-back'].filter(s => { \
             const r = document.querySelector(s).getBoundingClientRect(); \
             return r.left < 0 || r.top < 0 || r.right > innerWidth || r.bottom > innerHeight; \
             }).join(' ')",
        );
        assert_eq!(outside, "", "out of sight at {width} by {height}");
        let sideways = stack.js_string(
            "[document.documentElement, ...document.querySelectorAll('.nav-overlay, .nav-overlay *')] \
             .filter(e => e.scrollWidth > e.clientWidth + 1 \
               && ['auto', 'scroll'].includes(getComputedStyle(e).overflowX)) \
             .map(e => e.tagName + '.' + e.className).join(' ')",
        );
        assert_eq!(sideways, "", "scrolls sideways at {width} by {height}");
        stack.picture(&format!("settings-overlay-{width}x{height}"));
        stack.close_settings();
    }
    stack.assert_no_model_calls();
}

/// In a narrow window a long project name ends in an ellipsis, and the other names are whole.
#[test]
fn only_the_project_name_gives_way_in_the_breadcrumb() {
    let long = "Acme Portal for the regional clinics and their billing partners, second phase, \
                with the reports for the board and the archive of the years before";
    let stack = Stack::open_app(Seed::Inspect);
    stack.create_project(long, &INSPECTION);
    stack.set_window(1000, 800);
    stack.wait_only_the_project_name_cut();
    stack.assert_no_model_calls();
}

/// The movement a screen came in with.
const MOVED: &str = "getComputedStyle(document.querySelector('#console-page')).animationName";

/// With motion on every press still lands: a screen slides in from the side it lies on, and the
/// overlay appears. With less motion asked for nothing moves.
#[test]
fn motion_on_still_lands() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_reads("no movement as the system asks", MOVED, "none");
    stack.with_motion();
    stack.go_to_menu();
    stack.wait_reads("the menu to come in from the left", MOVED, "nav-from-left");
    stack.open_screen(&RULES);
    stack.wait_reads("Rules to come in from the right", MOVED, "nav-from-right");
    stack.go_to_menu();
    stack.open_screen(&INSPECTION);
    stack.open_settings();
    stack.wait_reads(
        "the overlay to appear",
        "getComputedStyle(document.querySelector('#overlay-panel')).animationName",
        "nav-rise",
    );
    stack.close_settings();
    stack.assert_no_model_calls();
}
