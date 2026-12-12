//! #1006, Tier 4: every text the app sends to a code host passes the seal sweep's key-value check
//! first. Here the seeded inspection is one saved before key values were recorded (its record is
//! taken out of the saved file before the server starts), so no text can be checked and every send
//! refuses (fail closed). On one of your own projects, with a token saved and a workspace folder
//! set, a click on Ship in Repository Workspace sends the one request, the server refuses it before
//! the push, the seal sweep's sentence shows under the control, and the link button opens the Docs
//! section on key values. The clone's commit and branch are the same before and after.

use super::full_app::{DOCS, INSPECTION, WORKSPACE};
use super::support::{made_up_secret, Seed, SeededProject, Stack};
use serde_json::{json, Value};

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, one of your own, with a made-up GitHub token saved in the app's
    /// in-memory credential store and a workspace folder set.
    pub const OwnProjectReadyToShip: Seed = Seed::variant("base").then(ready_to_ship);
}

fn ready_to_ship(project: &SeededProject) {
    let id = project.project;
    let answer = project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": false }),
    );
    assert_eq!(answer["project"]["client_engagement"], false, "{answer}");
    let saved = project.post(
        "/api/credentials/github_token",
        &json!({ "value": made_up_secret(&["ghp", "test"]) }),
    );
    assert_eq!(saved["ok"], true, "{saved}");
    let root = project.clone.parent().expect("the clone's folder");
    project.post(
        "/api/settings/workspace",
        &json!({ "path": root.to_string_lossy() }),
    );
}

/// Take the key-value record out of every saved inspection: the files then read as saved by a
/// build that recorded no key values.
fn saved_before_recording(data_dir: &std::path::Path) {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(o) => {
                o.remove("key_values");
                o.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let dir = data_dir.join("camerata/inspections");
    for entry in std::fs::read_dir(&dir).expect("the inspections folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            continue;
        }
        let mut json: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("json");
        strip(&mut json);
        std::fs::write(&path, json.to_string()).expect("writable");
    }
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn ship_with_an_unchecked_inspection_on_the_machine_refuses_before_the_push() {
    let stack = Stack::open_app_with(Seed::OwnProjectReadyToShip, saved_before_recording);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);
    let head_before = git(&stack.clone, &["rev-parse", "HEAD"]);
    let branch_before = git(&stack.clone, &["rev-parse", "--abbrev-ref", "HEAD"]);
    assert!(!head_before.is_empty(), "the seeded clone has a commit");

    stack.wait_for(
        "Ship to be enabled",
        "!!document.querySelector(\"[data-control='ship']:not([disabled])\")",
    );
    let before_ship = stack.mark();
    stack.click("[data-control='ship']", "Ship");
    stack.wait_text("[data-control='delivery-notice:ship']", "was not written:");
    stack.wait_text(
        "[data-control='delivery-notice:ship']",
        "needs the key-value check first",
    );
    stack.wait_text(
        "[data-control='delivery-docs-link:ship']",
        "Why it was not sent",
    );
    let sent: Vec<String> = stack
        .requests_since(before_ship)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(
        sent.len(),
        1,
        "the click sent the one ship request: {sent:?}"
    );
    assert!(sent[0].ends_with("/ship"), "{sent:?}");
    assert!(
        !stack.page_text().contains("ship failed"),
        "a refusal never reads as a failure"
    );

    // Nothing was pushed: the same commit on the same branch.
    assert_eq!(git(&stack.clone, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(
        git(&stack.clone, &["rev-parse", "--abbrev-ref", "HEAD"]),
        branch_before
    );

    // The link button opens the Docs section on key values.
    stack.click(
        "[data-control='delivery-docs-link:ship']",
        "Why it was not sent",
    );
    stack.wait_for("the Docs view", "!!document.querySelector('.docs-view')");
    stack.wait_text(".docs-view", "Key values in what the app sends");
    assert_eq!(stack.text(".cockpit-nav-tab.on").trim(), DOCS.tab);
    stack.assert_no_model_calls();
}
