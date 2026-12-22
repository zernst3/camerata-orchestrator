//! #1120 on the whole app: with **Deterministic checks only** the settings, the estimate and the
//! pre-flight show one line and no cost, the figures come back when the AI review is picked again
//! and an inspection started with it off ends on Review with no model call.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{js_str, ready_to_inspect, Seed, SeededProject, Stack};

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The project ready to inspect, as a client engagement.
    pub const InspectForAClient: Seed = Seed::variant("base").then(ready_for_a_client);
}

fn ready_for_a_client(project: &SeededProject) {
    ready_to_inspect(project);
    let id = project.project;
    let answer = project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": true }),
    );
    assert_eq!(answer["project"]["client_engagement"], true, "{answer}");
}

const LINE: &str = "This inspection makes no model calls, so it costs nothing.";
const HINT: &str = "Used when the AI review is on.";
const LIMIT: &str = "#inspection-spend-limit";

/// Pick a value of **Checks to run**, as the select does.
fn pick_checks(stack: &Stack, value: &str) {
    stack.js(&format!(
        "(() => {{ const s = document.querySelector('#inspection-checks'); s.value = {}; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()",
        js_str(value)
    ));
}

fn limit_is_off(stack: &Stack) -> bool {
    stack.js_bool(&format!(
        "document.querySelector({}).disabled",
        js_str(LIMIT)
    ))
}

fn inspect(stack: &Stack) {
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
}

#[test]
fn with_the_ai_review_off_the_cost_figures_give_way_to_one_line_and_the_run_costs_nothing() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.wait_text("#inspection-estimate", "Estimated cost");
    stack.type_into(LIMIT, "", "5");

    // AI review off: one line in the settings and one where the estimate was.
    pick_checks(&stack, "deterministic");
    stack.wait_text("#inspection-estimate", LINE);
    assert_eq!(stack.text("#inspection-estimate").trim(), LINE);
    let settings = stack.text("#inspection-run");
    assert!(
        settings.contains(LINE) && settings.contains(HINT),
        "{settings}"
    );
    assert!(!settings.contains('$'), "{settings}");
    assert!(limit_is_off(&stack));

    // On again: the figures and the field are back, with no reload.
    pick_checks(&stack, "all");
    stack.wait_text("#inspection-estimate", "Estimated cost");
    assert!(!limit_is_off(&stack));
    assert!(!stack.text("#inspection-run").contains(LINE));
    inspect(&stack);
    let preflight = stack.text("#inspection-preflight");
    assert!(preflight.contains("Projected cost: about $"), "{preflight}");

    // Off again (which closes the pre-flight), then its pre-flight and the run.
    pick_checks(&stack, "deterministic");
    stack.wait_text("#inspection-estimate", LINE);
    inspect(&stack);
    let preflight = stack.text("#inspection-preflight");
    assert!(preflight.contains(LINE), "{preflight}");
    assert!(preflight.contains("Files admitted"), "{preflight}");
    assert!(!preflight.contains('$'), "{preflight}");
    assert_eq!(
        stack.js_string("document.querySelector('#inspection-spend-limit').value"),
        "5",
        "the field kept its value"
    );
    stack.click("#preflight-start", "Start inspection");
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.assert_no_model_calls();
}

/// The project open on the Inspection screen with its rules proposed.
fn proposed(seed: Seed) -> Stack {
    let stack = Stack::open_app(seed);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.wait_text("#inspection-estimate", "Estimated cost");
    stack
}

/// How many inspections the store holds.
fn inspections(stack: &Stack) -> usize {
    let saved = stack.store("inspections");
    saved["entries"]
        .as_array()
        .unwrap_or_else(|| panic!("no list of inspections: {saved}"))
        .len()
}

/// Move the keyboard to `selector`.
fn focus(stack: &Stack, selector: &str) {
    stack.wait_for(
        &format!("{selector} to be on and ready"),
        &format!(
            "!!document.querySelector({}) && !document.querySelector({}).disabled",
            js_str(selector),
            js_str(selector)
        ),
    );
    stack.js(&format!(
        "document.querySelector({}).focus()",
        js_str(selector)
    ));
}

#[test]
fn by_keyboard_the_ai_review_is_switched_off_and_the_inspection_runs() {
    let stack = proposed(Seed::Inspect);
    focus(&stack, "#inspection-checks");
    // "Deterministic checks only" is the third of the three choices. The second press waits for
    // the screen to have taken the first.
    stack.key("ArrowDown");
    stack.wait_text(
        "#inspection-run",
        "The security floor and the linters are skipped.",
    );
    stack.key("ArrowDown");
    stack.wait_text("#inspection-estimate", LINE);
    focus(&stack, "[data-tour='run-inspection']");
    stack.key("Enter");
    focus(&stack, "#preflight-start");
    stack.key("Enter");
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.assert_no_model_calls();
}

#[test]
fn a_client_project_is_refused_without_a_limit_and_starts_once_one_is_typed() {
    let stack = proposed(Seed::InspectForAClient);
    pick_checks(&stack, "deterministic");
    stack.wait_text("#inspection-estimate", LINE);
    assert!(!limit_is_off(&stack), "a client start needs the limit");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_text(".preflight-refusal", "spend limit");
    assert!(stack
        .text("#inspection-preflight")
        .contains("No limit is suggested because this inspection costs nothing."));
    assert!(stack.js_bool("document.querySelector('#preflight-start').disabled"));

    stack.type_into(LIMIT, "", "1");
    inspect(&stack);
    stack.click("#preflight-start", "Start inspection");
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.assert_no_model_calls();
}

/// Attempts to break it: the choice switched while the pre-flight is loading, a limit that
/// cannot be read corrected after the AI review is off, and Start pressed twice.
#[test]
fn switching_while_loading_a_bad_limit_and_two_presses_of_start_leave_one_inspection() {
    let stack = proposed(Seed::Inspect);
    // Switch while the pre-flight is being worked out: no figure from the old choice is left.
    stack.js(
        "(() => { document.querySelector(\"[data-tour='run-inspection']\").click(); \
         const s = document.querySelector('#inspection-checks'); s.value = 'deterministic'; \
         s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()",
    );
    stack.wait_text("#inspection-estimate", LINE);
    assert!(
        !stack.page_text().contains("Projected cost: about $"),
        "{}",
        stack.page_text()
    );

    // A limit that cannot be read, typed with the AI review on, corrected with it off.
    pick_checks(&stack, "all");
    stack.wait_text("#inspection-estimate", "Estimated cost");
    stack.type_into(LIMIT, "", "five");
    pick_checks(&stack, "deterministic");
    stack.wait_text("#inspection-estimate", LINE);
    assert!(
        !limit_is_off(&stack),
        "the field stays open to be corrected"
    );
    stack.type_into(LIMIT, "", "5");
    stack.wait_for(
        "the field to be off once it reads as a figure",
        "document.querySelector('#inspection-spend-limit').disabled",
    );

    inspect(&stack);
    // The seed brings an inspection of its own.
    let saved_before = inspections(&stack);
    stack.js(
        "(() => { const b = document.querySelector('#preflight-start'); b.click(); b.click(); \
         return true; })()",
    );
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    assert_eq!(inspections(&stack), saved_before + 1);
    stack.assert_no_model_calls();
}
