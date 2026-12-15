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

/// The ids of the rows the list shows, newest first.
fn listed(stack: &Stack) -> Vec<String> {
    stack
        .js("T.all('.history-row').map((e) => e.getAttribute('data-inspection'))")
        .as_array()
        .expect("the rows")
        .iter()
        .map(|v| v.as_str().expect("an id").to_string())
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

fn back_to_the_list(stack: &Stack) {
    stack.click(".history-back", "Back to saved inspections");
    stack.wait_text(".history-count", "2 inspections");
}

#[test]
fn two_inspections_are_listed_after_a_restart_opened_read_only_and_the_older_one_exports_again() {
    let mut stack = Stack::open_app(Seed::Inspect);

    // Two inspections, each started from the Inspection tab. The page is loaded afresh between
    // them, as a reviewer who comes back to the app does; the second Propose rules must leave the
    // first inspection where it was.
    run_inspection(&stack, false);
    stack.reload();
    run_inspection(&stack, true);
    stack.assert_no_model_calls();

    // Quit and open the app again: nothing the first session held in memory is left.
    stack.quit_and_reopen_app();
    open_project_start_over(&stack, &SAVED_INSPECTIONS);
    stack.wait_text(".history-count", "2 inspections");
    let ids = listed(&stack);
    assert_eq!(ids.len(), 2, "both inspections are listed: {ids:?}");
    let (newer, older) = (ids[0].clone(), ids[1].clone());
    assert_ne!(newer, older);
    // Each row says its state, its repository and its count of major problems.
    let rows = stack.js_string("T.all('.history-row').map((e) => e.innerText).join('||')");
    for row in rows.split("||") {
        assert!(row.contains("Complete"), "the state: {row}");
        assert!(row.contains("acme/portal"), "the repository: {row}");
    }
    assert_eq!(saved_row(&stack, &newer)["latest"], true);
    assert_eq!(saved_row(&stack, &older)["latest"], false);

    // Open the newer one: it is the latest, so it is not read only.
    open_row(&stack, &newer);
    stack.wait_text(".history-opened-kind", "Latest inspection");
    assert!(!stack.page_text().contains(READ_ONLY));
    back_to_the_list(&stack);

    // Open the older one: read only, with its own findings.
    open_row(&stack, &older);
    stack.wait_text(".history-opened-kind", "Earlier inspection, read only");
    stack.wait_text(".review-read-only-msg", READ_ONLY);
    let shell = support::get_json(&format!("{}/review?inspection={older}", stack.api));
    assert_eq!(shell["run_id"], older.as_str());

    // Export it again: the request names the older inspection, the package is recorded on it and
    // not on the newer one, and the zip is the package.
    let mark = stack.mark();
    let export = start_export(&stack);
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
