//! #787 round 2, must-fix 3: the Rule index row in Inspection settings, clicked through. An
//! internal Agent finder project shows the row as Off; one pick of On sends the one write on the
//! step-models route, the project the server holds has the rule index on, and after a reload the
//! row reads On from the server.

use super::full_app::INSPECTION;
use super::support::{get_json, Seed, SeededProject, Stack};
use serde_json::json;

/// The row's select: `is-model-<step key>`.
const ROW: &str = "#is-model-finder_rule_index";

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, internal, on the Agent finder (the row shows only with it).
    pub const AgentFinder: Seed = Seed::variant("base").then(use_the_agent_finder);
}

fn use_the_agent_finder(project: &SeededProject) {
    let id = project.project;
    project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": false }),
    );
    let answer = project.post(
        &format!("/api/projects/{id}/step-models"),
        &json!({ "step": "finder", "model": "agent" }),
    );
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["project"]["review"]["finder"], "agent", "{answer}");
}

fn rule_index_on_server(stack: &Stack) -> bool {
    let project = get_json(&format!("{}/api/projects/active", stack.server));
    project["review"]["finder_rule_index"] == true
}

#[test]
fn the_rule_index_row_starts_off_and_one_pick_of_on_saves_it_on_the_server() {
    let stack = Stack::open_app(Seed::AgentFinder);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_settings();
    stack.wait_for(
        "the Rule index row",
        &format!("!!document.querySelector('{ROW}')"),
    );
    stack.wait_reads(
        "the agent finder in the inspection settings",
        "T.find('.inspection-settings').getAttribute('data-finder')",
        "agent",
    );
    stack.wait_reads(
        "the rule index to start off",
        &format!("T.find('{ROW}').value"),
        "off",
    );
    assert!(!rule_index_on_server(&stack), "the rule index starts off");

    // One pick of On: one write on the step-models route, and the row says it saved.
    let before = stack.mark();
    stack.js(&format!(
        "(() => {{ const s = T.find('{ROW}'); s.value = 'on'; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()"
    ));
    stack.wait_text(".inspection-settings-saved", "Saved");
    let writes: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(writes.len(), 1, "one pick sends one write: {writes:?}");
    assert!(writes[0].ends_with("/step-models"), "{writes:?}");
    assert!(
        rule_index_on_server(&stack),
        "the server holds the rule index on"
    );

    // After a reload the row reads On from the server.
    stack.reload();
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_settings();
    stack.wait_for(
        "the Rule index row to read On",
        &format!(
            "document.querySelector('{ROW}') && document.querySelector('{ROW}').value === 'on'"
        ),
    );
    stack.assert_no_model_calls();
}
