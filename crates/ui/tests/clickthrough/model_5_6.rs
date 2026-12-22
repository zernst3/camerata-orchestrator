//! #1613 part 1 on the whole app: Opus 5.6 is offered for the finder, the Inspection estimate
//! prices it, the pick outlives a reload and a server restart, and a new project still starts on
//! the 5.5 defaults. No model is called.

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{get_json, Seed, Stack};

const FINDER: &str = "#is-model-finder_model";
const STAGES: &str = ".audit-cost-stages";

fn open_estimate(stack: &Stack) {
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.wait_for_screen(&INSPECTION);
    stack.settle(before, INSPECTION.boot_reads);
    stack.wait_text(STAGES, "Finder stage about $");
}

fn shown(stack: &Stack) -> String {
    stack.js_string(&format!("T.find('{FINDER}').value"))
}

#[test]
fn opus_5_6_picked_as_finder_is_priced_and_no_default_moves() {
    let mut stack = Stack::open_app(Seed::WithProposedRule);
    open_estimate(&stack);
    assert!(
        !shown(&stack).contains("-5-6"),
        "nothing starts on a 5.6 model: {}",
        shown(&stack)
    );
    for id in ["claude-opus-5-6", "claude-sonnet-5-6"] {
        assert!(
            stack.js_bool(&format!(
                "[...T.find('{FINDER}').options].some(o => o.value === '{id}')"
            )),
            "{id} is offered"
        );
    }

    stack.js(&format!(
        "(() => {{ const s = T.find('{FINDER}'); s.value = 'claude-opus-5-6'; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()"
    ));
    stack.wait_text(".inspection-settings-saved", "Saved");
    stack.wait_text(STAGES, "Finder stage about $");
    let priced = stack.text(STAGES);
    assert!(!priced.contains("about $0.00 "), "{priced}");
    let note = stack.text("#inspection-estimate");
    assert!(!note.to_lowercase().contains("no price"), "{note}");

    stack.restart_server();
    stack.reload();
    open_estimate(&stack);
    assert_eq!(shown(&stack), "claude-opus-5-6");

    let (status, _) = super::support::post_json(
        &format!("{}/api/projects", stack.server),
        &json!({ "name": "acme-new", "repos": [] }),
    );
    assert_eq!(status, 200);
    let projects = get_json(&format!("{}/api/projects", stack.server));
    let new = projects
        .as_array()
        .and_then(|all| all.iter().find(|p| p["name"] == "acme-new"))
        .unwrap_or_else(|| panic!("no new project in {projects}"));
    for defaults in [&new["review"], &new["step_models"]] {
        assert!(!defaults.to_string().contains("-5-6"), "{new}");
    }
    assert!(new["step_models"].to_string().contains("-5-5"), "{new}");
    stack.assert_no_model_calls();
}
