//! #1189: every inspection of a project can be opened again after the app is closed and opened.
//! The story runs two inspections on the recorded judgments (no model is called), quits the app
//! and opens it again, finds both on the project's Saved inspections screen, opens each one, and
//! exports the older one again.
//!
//! The screen is a [`Screen`] value of this file, as the story harness asks.

use serde_json::{json, Value};

use super::full_app::INSPECTION;
use super::support::{self, Screen, Seed, Stack};
use super::{finish_export, start_export, workbook_text};

/// The Saved inspections screen of a project: the list under the Inspection tab (the future
/// sub-screen of #1178 mounts the same component).
const SAVED_INSPECTIONS: Screen = Screen {
    tab: "Inspection",
    shows: (
        ".saved-inspections-screen .history-heading",
        "Saved inspections",
    ),
    boot_reads: &["/inspection-history"],
};

const READ_ONLY: &str = "This is an earlier inspection. It is read only.";

/// Open the project when the app holds an unfinished onboarding of it: the app asks "Continue
/// where you left off" or "Start over", with neither chosen for the operator. Start over clears
/// the saved draft and shows the Inspection screen with nothing on it but the list.
fn open_project_start_over(stack: &Stack, landing: &Screen) {
    let before = stack.mark();
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.click(".onboard-leave-actions button", "Start over");
    stack.wait_for_screen(landing);
    stack.settle(before, landing.boot_reads);
}

/// Start an inspection on the seeded repository, as a person does, and read its findings: browse
/// to the folder, propose rules, inspect, read the pre-flight, press Start, open Review.
/// `start_over` when the project holds an unfinished onboarding from an earlier inspection.
fn run_inspection(stack: &Stack, start_over: bool) {
    if start_over {
        open_project_start_over(stack, &INSPECTION);
    } else {
        stack.open_project("Acme Portal", &INSPECTION);
    }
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
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.settle(before_start, &["/review/tree"]);
}

/// Rule on every row the export gate holds, through the app's own decision route, so the first
/// inspection can be exported: the decisions are made while it is the latest, and the older
/// inspection keeps them as it had them.
fn decide_what_the_gate_holds(stack: &Stack) {
    let gate_url = format!("{}/review/export-gate", stack.api);
    for _ in 0..3 {
        let gate = support::get_json(&gate_url);
        let keys: Vec<String> = ["held", "merged_without_decision"]
            .iter()
            .flat_map(|list| gate[list].as_array().cloned().unwrap_or_default())
            .filter_map(|row| row["key"].as_str().map(str::to_string))
            .collect();
        if keys.is_empty() {
            return;
        }
        for key in keys {
            let (status, body) = support::post_json(
                &format!("{}/decisions", stack.api),
                &json!({
                    "scope": "site", "key": key, "state": "confirmed",
                    "reason": "confirmed by the story before the next inspection",
                    "decided_by": "reviewer"
                }),
            );
            assert_eq!(status, 200, "{key}: {body}");
        }
    }
}

/// The ids of the rows the list shows, newest first.
fn listed(stack: &Stack) -> Vec<String> {
    stack
        .js_string("T.all('.history-row').map((e) => e.getAttribute('data-inspection')).join('|')")
        .split('|')
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

/// The server's own row of `id` (what it saved), by the list route.
fn saved_row(stack: &Stack, id: &str) -> Value {
    let page = support::get_json(&format!("{}/inspection-history", stack.api));
    page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("{id} is not in the list: {page}"))
        .clone()
}

fn open_row(stack: &Stack, id: &str) {
    stack.click(
        &format!(".history-row[data-inspection='{id}'] .history-open"),
        "",
    );
    stack.wait_text(".history-opened-title", "Inspection of");
    stack.wait_text(".triage-tab", "Tree");
}

fn back_to_the_list(stack: &Stack, count: usize) {
    stack.click(".history-back", "Back to saved inspections");
    stack.wait_text(".history-count", &format!("{count} inspections"));
}

#[test]
fn two_inspections_are_listed_after_a_restart_opened_read_only_and_the_older_one_exports_again() {
    let mut stack = Stack::open_app(Seed::Inspect);
    // The inspections the project holds before the story runs its own.
    let held = support::get_json(&format!("{}/inspection-history", stack.api))["total"]
        .as_u64()
        .expect("a count") as usize;
    let count = held + 2;

    // Two inspections, each started from the Inspection tab. The page is loaded afresh between
    // them, as a reviewer who comes back to the app does; the second Propose rules must leave the
    // first inspection where it was.
    run_inspection(&stack, false);
    decide_what_the_gate_holds(&stack);
    stack.reload();
    run_inspection(&stack, true);
    stack.assert_no_model_calls();

    // Quit and open the app again: nothing the first session held in memory is left.
    stack.quit_and_reopen_app();
    open_project_start_over(&stack, &SAVED_INSPECTIONS);
    stack.wait_text(".history-count", &format!("{count} inspections"));
    let ids = listed(&stack);
    assert_eq!(ids.len(), count, "every inspection is listed: {ids:?}");
    // The story's own two are the newest.
    let (newer, older) = (ids[0].clone(), ids[1].clone());
    assert_ne!(newer, older);
    // Each row says its state, its repository and its count of major problems.
    let rows = stack.js_string("T.all('.history-row').map((e) => e.innerText).join('||')");
    for row in rows.split("||").take(2) {
        assert!(row.contains("Complete"), "the state: {row}");
        assert!(row.contains("acme/portal"), "the repository: {row}");
    }
    assert_eq!(saved_row(&stack, &newer)["latest"], true);
    assert_eq!(saved_row(&stack, &older)["latest"], false);

    // Open the newer one: it is the latest, so it is not read only.
    open_row(&stack, &newer);
    stack.wait_text(".history-opened-kind", "Latest inspection");
    assert!(!stack.page_text().contains(READ_ONLY));
    back_to_the_list(&stack, count);

    // Open the older one: read only, with its own findings.
    open_row(&stack, &older);
    stack.wait_text(".history-opened-kind", "Earlier inspection, read only");
    stack.wait_text(".review-read-only-msg", READ_ONLY);
    let shell = support::get_json(&format!("{}/review?inspection={older}", stack.api));
    assert_eq!(shell["run_id"], older.as_str());

    let gate = support::get_json(&format!(
        "{}/review/export-gate?inspection={older}",
        stack.api
    ));
    assert!(
        gate["held"].as_array().is_some_and(Vec::is_empty),
        "the older inspection holds nothing, as it was decided before the next one: {gate}"
    );
    // Export it again: the request names the older inspection, the package is recorded on it and
    // not on the newer one, and the zip is the package.
    let mark = stack.mark();
    let export = start_export(&stack);
    stack.wait_for("the export's answer", "T.count('.toast-msg') > 0");
    let said = stack.js_string("T.all('.toast-msg').map((e) => e.textContent).join(' | ')");
    assert!(
        said.contains("Product export saved."),
        "the export said: {said}"
    );
    let zip_bytes = finish_export(&stack, export);
    let sent: Vec<String> = stack
        .requests_since(mark)
        .into_iter()
        .filter(|r| r.path().ends_with("/product-export"))
        .map(|r| r.target)
        .collect();
    assert_eq!(sent.len(), 1, "one export: {sent:?}");
    assert!(
        sent[0].ends_with(&format!("inspection={older}")),
        "the export named the inspection on screen: {sent:?}"
    );
    assert!(
        !workbook_text(&zip_bytes).is_empty(),
        "the package holds a workbook"
    );
    assert_eq!(saved_row(&stack, &older)["packaged"], true);
    assert_eq!(saved_row(&stack, &newer)["packaged"], false);
    // No model was asked for anything after the app opened again.
    let (after_open, _) = stack.app_server().provider_connections();
    assert!(after_open.is_empty(), "{after_open:?}");
}
