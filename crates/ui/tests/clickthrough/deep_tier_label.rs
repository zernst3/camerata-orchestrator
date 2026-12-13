//! PO ruling on #487 (PR 1055 round 2): the app names the opt-in deep tier "Deep security review",
//! the name the client package's list of model stages uses, so the app and the package say the
//! same thing and never say compliance. The seed is the base project ready to inspect; the person
//! adds the repository, proposes rules and picks "All checks", which calls a model, so the deep
//! tier's row shows (the `soc2` flag is on by default).

use serde_json::json;

use super::support::{Seed, Stack};

#[test]
fn the_deep_tier_is_named_deep_security_review_on_the_inspection_screen() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.open_project("Acme Portal", &super::full_app::INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");

    // All checks call a model, so the deep tier is offered.
    stack.wait_for(
        "the Checks to run select",
        "!!document.querySelector('#inspection-checks')",
    );
    stack.js(
        "(() => { const s = document.querySelector('#inspection-checks'); s.value = 'all'; \
         s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()",
    );
    stack.wait_text(".audit-model-label", "Deep security review (opt-in)");
    let page = stack.page_text();
    assert!(
        !page.contains("Deep compliance"),
        "the old name is gone from the screen:\n{page}"
    );
    stack.assert_no_model_calls();
}
