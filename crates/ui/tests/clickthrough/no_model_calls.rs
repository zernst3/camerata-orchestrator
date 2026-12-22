//! #1120 on the whole app: with **Deterministic checks only** the settings, the estimate and the
//! pre-flight show one line and no cost, the figures come back when the AI review is picked again
//! and an inspection started with it off ends on Review with no model call.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{js_str, Seed, Stack};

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
