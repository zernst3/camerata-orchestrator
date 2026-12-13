//! #794 on the whole app: Inspection, **Schedule health**, the **Scheduler entry** row. Install
//! the entry through its dialog, show it, then remove it, each with the owner's click, against
//! the server in this process. The server's scheduler host is the harness's
//! ([`super::app_server::SchedulerRig`]): a temporary home folder and a recording stand-in for
//! launchd, so nothing reaches the real LaunchAgents folder or launchd. No model is called.

use super::full_app::INSPECTION;
use super::support::{js_str, Seed, Stack};

const NOT_INSTALLED: &str = "Not installed. Scheduled inspections run only while Camerata is open.";
const INSTALLED: &str = "Installed. Checks every 60 minutes and at login.";
const NOT_LOADED: &str = "The entry file is there but launchd is not running it, so scheduled \
     inspections run only while Camerata is open.";
const INSTALL_ROUTE: &str = "/api/schedule/scheduler-entry/install";
const REMOVE_ROUTE: &str = "/api/schedule/scheduler-entry/remove";
const TEXT_BOX: &str = "[data-control='scheduler-entry-dialog-text']";

fn text_box(stack: &Stack) -> String {
    stack.js_string(&format!(
        "document.querySelector({}).value",
        js_str(TEXT_BOX)
    ))
}

fn posts_to(stack: &Stack, since: usize, route: &str) -> usize {
    stack
        .requests_since(since)
        .iter()
        .filter(|r| r.method == "POST" && r.path() == route)
        .count()
}

#[test]
fn the_scheduler_entry_is_installed_shown_and_removed_only_on_the_owners_clicks() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    let rig = stack.app_server().scheduler.clone();

    // Inspection, Schedule health: the row reads Not installed.
    stack.click(
        "[data-control='inspection-view-schedule-health']",
        "Schedule health",
    );
    stack.wait_text("[data-control='scheduler-entry-sentence']", NOT_INSTALLED);
    assert_eq!(
        stack.text("[data-control='scheduler-entry-status']"),
        "Warning"
    );

    // Install scheduler entry opens the dialog: the path, the label, the whole text and the
    // command, before anything is sent or written.
    let before = stack.mark();
    stack.click(
        "[data-control='scheduler-entry-install']",
        "Install scheduler entry",
    );
    let path = rig.entry_path();
    stack.wait_text(
        "[data-control='scheduler-entry-dialog-path']",
        path.to_str().unwrap(),
    );
    assert_eq!(
        stack.text("[data-control='scheduler-entry-dialog-label']"),
        "com.cantusworks.camerata.scheduler"
    );
    let shown = text_box(&stack);
    assert!(shown.contains("<string>run-due</string>"), "{shown}");
    assert!(
        stack.page_text().contains("camerata schedule run-due"),
        "the dialog names the command"
    );
    assert!(stack.js_bool(&format!(
        "document.querySelector({}).readOnly",
        js_str(TEXT_BOX)
    )));
    assert_eq!(
        posts_to(&stack, before, INSTALL_ROUTE),
        0,
        "nothing sent yet"
    );
    assert!(!path.exists(), "nothing written yet");
    assert!(rig.calls().is_empty(), "launchd not asked yet");

    // Install: one request, the file holds exactly the text shown, launchd registered it.
    stack.click(
        "[data-control='scheduler-entry-confirm-install']",
        "Install",
    );
    stack.wait_text("[data-control='scheduler-entry-sentence']", INSTALLED);
    assert_eq!(posts_to(&stack, before, INSTALL_ROUTE), 1);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), shown);
    assert!(
        rig.calls()
            .iter()
            .any(|c| c == &format!("bootstrap {}", path.display())),
        "{:?}",
        rig.calls()
    );
    assert_eq!(
        stack.text("[data-control='scheduler-entry-status']"),
        "Pass"
    );

    // Show entry: the file as it is on disk, read-only.
    stack.click("[data-control='scheduler-entry-show']", "Show entry");
    stack.wait_for(
        "the Show entry dialog",
        &format!("!!document.querySelector({})", js_str(TEXT_BOX)),
    );
    assert_eq!(text_box(&stack), std::fs::read_to_string(&path).unwrap());
    stack.click("[data-control='scheduler-entry-close']", "Close");

    // Remove asks first; Remove in the question unregisters it and deletes the file.
    let before = stack.mark();
    stack.click("[data-control='scheduler-entry-remove']", "Remove");
    stack.wait_text(
        "[data-control='scheduler-entry-remove-question']",
        "Remove the scheduler entry?",
    );
    assert_eq!(
        posts_to(&stack, before, REMOVE_ROUTE),
        0,
        "the question sends nothing"
    );
    stack.click("[data-control='scheduler-entry-remove-confirm']", "Remove");
    stack.wait_text("[data-control='scheduler-entry-sentence']", NOT_INSTALLED);
    assert_eq!(posts_to(&stack, before, REMOVE_ROUTE), 1);
    assert!(!path.exists(), "the file is gone");
    assert!(rig
        .calls()
        .iter()
        .any(|c| c == "bootout com.cantusworks.camerata.scheduler"));
    stack.assert_no_model_calls();
}

#[test]
fn a_failed_install_shows_its_sentence_and_leaves_nothing_behind() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    let rig = stack.app_server().scheduler.clone();
    rig.fail_next_bootstrap("Bootstrap failed: 5: Input/output error");

    stack.click(
        "[data-control='inspection-view-schedule-health']",
        "Schedule health",
    );
    stack.wait_text("[data-control='scheduler-entry-sentence']", NOT_INSTALLED);
    stack.click(
        "[data-control='scheduler-entry-install']",
        "Install scheduler entry",
    );
    stack.click(
        "[data-control='scheduler-entry-confirm-install']",
        "Install",
    );
    stack.wait_text(
        "[data-control='scheduler-entry-dialog-error']",
        "Not installed: Bootstrap failed: 5: Input/output error.",
    );
    assert!(!rig.entry_path().exists(), "the file is removed again");
    assert_eq!(
        stack.text("[data-control='scheduler-entry-sentence']"),
        NOT_INSTALLED
    );
    stack.assert_no_model_calls();
}

#[test]
fn an_entry_launchd_let_go_reads_blocked_and_reinstall_registers_it_again() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    let rig = stack.app_server().scheduler.clone();
    let health = "[data-control='inspection-view-schedule-health']";

    stack.click(health, "Schedule health");
    stack.wait_text("[data-control='scheduler-entry-sentence']", NOT_INSTALLED);
    stack.click(
        "[data-control='scheduler-entry-install']",
        "Install scheduler entry",
    );
    stack.click(
        "[data-control='scheduler-entry-confirm-install']",
        "Install",
    );
    stack.wait_text("[data-control='scheduler-entry-sentence']", INSTALLED);

    // launchd lets the job go while the file stays; the view, opened again, asks launchd.
    rig.let_go_outside_camerata();
    stack.click(health, "Schedule health");
    stack.click(health, "Schedule health");
    stack.wait_text("[data-control='scheduler-entry-sentence']", NOT_LOADED);
    assert_eq!(
        stack.text("[data-control='scheduler-entry-status']"),
        "Blocked"
    );
    assert!(rig.entry_path().exists(), "the file is still there");

    // Reinstall opens the dialog; Install registers the file again.
    let before = stack.mark();
    let bootstraps =
        |calls: Vec<String>| calls.iter().filter(|c| c.starts_with("bootstrap")).count();
    let registered = bootstraps(rig.calls());
    stack.click("[data-control='scheduler-entry-reinstall']", "Reinstall");
    stack.click(
        "[data-control='scheduler-entry-confirm-install']",
        "Install",
    );
    stack.wait_text("[data-control='scheduler-entry-sentence']", INSTALLED);
    assert_eq!(posts_to(&stack, before, INSTALL_ROUTE), 1);
    assert_eq!(bootstraps(rig.calls()), registered + 1, "{:?}", rig.calls());
    assert_eq!(
        stack.text("[data-control='scheduler-entry-status']"),
        "Pass"
    );
    stack.assert_no_model_calls();
}
