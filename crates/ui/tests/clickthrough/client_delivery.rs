//! #785, Tier 4: on a client engagement a click on Push or Ship in Repository Workspace sends the
//! one request, the server refuses it before any call to the code host, the owner's notice shows
//! under the control, and the link button opens the Docs section on delivery. The seeded project is
//! a client engagement (set explicitly by the seed, never left to a default) and its clone is real:
//! the test reads the clone's commit and branch before and after, and they are the same.

use super::full_app::{DOCS, INSPECTION, WORKSPACE};
use super::support::{Seed, SeededProject, Stack};
use serde_json::json;

const NOTICE: &str = "Not sent. On a client engagement, delivery to the client's repository waits for the approval step, which is not built yet. Nothing left this machine.";

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, a client engagement.
    pub const ClientEngagement: Seed = Seed::variant("base").then(make_it_a_client_engagement);
}

fn make_it_a_client_engagement(project: &SeededProject) {
    let id = project.project;
    let answer = project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": true }),
    );
    assert_eq!(answer["project"]["client_engagement"], true, "{answer}");
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn a_client_engagement_refuses_push_and_ship_in_repository_workspace_and_sends_nothing() {
    let stack = Stack::open_app(Seed::ClientEngagement);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);
    let head_before = git(&stack.clone, &["rev-parse", "HEAD"]);
    let branch_before = git(&stack.clone, &["rev-parse", "--abbrev-ref", "HEAD"]);
    assert!(!head_before.is_empty(), "the seeded clone has a commit");

    // Push: enabled, and a click shows the notice under it with the link button.
    stack.wait_for(
        "Push to be enabled",
        "!!document.querySelector(\"[data-control='push']:not([disabled])\")",
    );
    let before_push = stack.mark();
    stack.click("[data-control='push']", "Push");
    stack.wait_text("[data-control='delivery-notice:push']", NOTICE);
    stack.wait_text(
        "[data-control='delivery-docs-link:push']",
        "What the approval step will do",
    );
    let sent: Vec<String> = stack
        .requests_since(before_push)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(
        sent.len(),
        1,
        "the click sent the one push request and nothing else: {sent:?}"
    );
    assert!(sent[0].ends_with("/git/push"), "{sent:?}");

    // Ship: the same, under its own control.
    stack.wait_for(
        "Ship to be enabled",
        "!!document.querySelector(\"[data-control='ship']:not([disabled])\")",
    );
    let before_ship = stack.mark();
    stack.click("[data-control='ship']", "Ship");
    stack.wait_text("[data-control='delivery-notice:ship']", NOTICE);
    let sent: Vec<String> = stack
        .requests_since(before_ship)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].ends_with("/ship"), "{sent:?}");

    // Local work is untouched: the same commit on the same branch.
    assert_eq!(git(&stack.clone, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(
        git(&stack.clone, &["rev-parse", "--abbrev-ref", "HEAD"]),
        branch_before
    );

    // The link button opens the Docs section on delivery.
    stack.click(
        "[data-control='delivery-docs-link:push']",
        "What the approval step will do",
    );
    stack.wait_for("the Docs view", "!!document.querySelector('.docs-view')");
    stack.wait_text(".docs-view", "Delivery to a client's repository");
    assert_eq!(stack.text(".cockpit-nav-tab.on").trim(), DOCS.tab);
    stack.assert_no_model_calls();
}

/// #814, Tier 4: on the Rules screen of a client engagement, Emit rules locally with **Save emits
/// on a new branch** and **Push to GitHub** ticked sends the one request, the real server refuses
/// it before it reads the token or touches the clone, and the notice shows under Emit with its
/// link button. The clone keeps its commit and branch.
#[test]
fn a_client_engagement_refuses_emit_with_push_on_the_rules_screen_and_sends_nothing() {
    use super::full_app::RULES;
    let stack = Stack::open_app(Seed::ClientEngagement);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&RULES);
    let head_before = git(&stack.clone, &["rev-parse", "HEAD"]);
    let branch_before = git(&stack.clone, &["rev-parse", "--abbrev-ref", "HEAD"]);

    stack.click("[data-control='emit-branch']", "");
    stack.wait_for(
        "Push to GitHub to be enabled",
        "!!document.querySelector(\"[data-control='emit-push']:not([disabled])\")",
    );
    stack.click("[data-control='emit-push']", "");
    stack.wait_for(
        "Emit to be enabled",
        "!!document.querySelector(\"[data-control='emit-local']:not([disabled])\")",
    );
    let before = stack.mark();
    stack.click("[data-control='emit-local']", "Emit rules locally");
    stack.wait_text("[data-control='delivery-notice:emit-local']", NOTICE);
    stack.wait_text(
        "[data-control='delivery-docs-link:emit-local']",
        "What the approval step will do",
    );
    let sent: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(sent.len(), 1, "the one emit and nothing else: {sent:?}");
    assert!(sent[0].ends_with("/emit-local"), "{sent:?}");

    // Local work is untouched: the same commit on the same branch.
    assert_eq!(git(&stack.clone, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(
        git(&stack.clone, &["rev-parse", "--abbrev-ref", "HEAD"]),
        branch_before
    );

    stack.click(
        "[data-control='delivery-docs-link:emit-local']",
        "What the approval step will do",
    );
    stack.wait_for("the Docs view", "!!document.querySelector('.docs-view')");
    stack.wait_text(".docs-view", "Delivery to a client's repository");
    assert_eq!(stack.text(".cockpit-nav-tab.on").trim(), DOCS.tab);
    stack.assert_no_model_calls();
}
