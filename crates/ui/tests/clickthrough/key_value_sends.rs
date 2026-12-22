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
    /// [`Seed::OwnProjectReadyToShip`] with one repo-local rule on its repository, so Emit rules
    /// locally has a governance file to write there.
    pub const OwnProjectWithARule: Seed = Seed::variant("base").then(ready_to_ship_with_a_rule);
    /// [`Seed::OwnProjectWithARule`] whose pushes land in a bare repository on this machine
    /// ([`code_host`]) in place of the code host.
    pub const OwnProjectWithACodeHost: Seed = Seed::variant("base").then(with_a_code_host);
}

/// The bare repository that stands in for the code host, beside the seeded clone.
fn code_host(clone: &std::path::Path) -> std::path::PathBuf {
    clone.with_file_name("code-host.git")
}

/// Point the clone's pushes of `acme/portal` at [`code_host`], through the clone's own git
/// settings: the push names the code host's URL with the token in it, and git rewrites that one
/// URL. The token is made up here, and fixed so the rewrite can name it.
fn with_a_code_host(project: &SeededProject) {
    ready_to_ship_with_a_rule(project);
    let token = ["ghp", "clickthrough", "host"].join("-");
    let saved = project.post("/api/credentials/github_token", &json!({ "value": token }));
    assert_eq!(saved["ok"], true, "{saved}");
    let host = code_host(project.clone);
    std::fs::create_dir_all(&host).expect("the code host's folder");
    git(&host, &["init", "-q", "--bare"]);
    let rewrite = format!("url.file://{}.insteadOf", host.display());
    let from = format!("https://x-access-token:{token}@github.com/acme/portal.git");
    git(project.clone, &["config", &rewrite, &from]);
}

fn ready_to_ship_with_a_rule(project: &SeededProject) {
    ready_to_ship(project);
    let id = project.project;
    let saved = project.post(
        &format!("/api/projects/{id}/ruleset"),
        &json!({ "selections": [{ "rule_id": "ORCH-BUDGET-MONITOR-1", "repos": ["acme/portal"] }] }),
    );
    assert_eq!(saved["ok"], true, "{saved}");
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

/// #1006 review round 2, with #814's per-repository notice: on the Rules screen of one of your own
/// projects, with the same unchecked inspection on the machine, Emit rules locally with **Save emits
/// on a new branch** and **Push to GitHub** ticked sends the one request; the real server refuses
/// that repository's governance update before any local work, and the seal sweep's sentence shows
/// as the notice under Emit with the link to the key-value Docs section, never as a failure line.
/// The clone keeps its commit and branch.
#[test]
fn emit_with_push_and_an_unchecked_inspection_shows_the_key_value_notice_under_emit() {
    use super::full_app::RULES;
    let stack = Stack::open_app_with(Seed::OwnProjectWithARule, saved_before_recording);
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
    stack.wait_text(
        "[data-control='delivery-notice:emit-local']",
        "The governance update was not written:",
    );
    stack.wait_text(
        "[data-control='delivery-notice:emit-local']",
        "needs the key-value check first",
    );
    stack.wait_text(
        "[data-control='delivery-docs-link:emit-local']",
        "Why it was not sent",
    );
    let sent: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(sent.len(), 1, "the one emit and nothing else: {sent:?}");
    assert!(sent[0].ends_with("/emit-local"), "{sent:?}");

    // Nothing was written or pushed: the same commit on the same branch.
    assert_eq!(git(&stack.clone, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(
        git(&stack.clone, &["rev-parse", "--abbrev-ref", "HEAD"]),
        branch_before
    );

    stack.click(
        "[data-control='delivery-docs-link:emit-local']",
        "Why it was not sent",
    );
    stack.wait_for("the Docs view", "!!document.querySelector('.docs-view')");
    stack.wait_text(".docs-view", "Key values in what the app sends");
    assert_eq!(stack.text(".cockpit-nav-tab.on").trim(), DOCS.tab);
    stack.assert_no_model_calls();
}

/// #1006 with #1005: an inspection saved before key values were recorded, a refused send, the
/// check offered under the refusal, and the same send going through. The repository has moved on
/// since the inspection, so the check reads the inspection's commit from git history.
#[test]
fn a_refused_send_goes_through_after_the_check_offered_under_it() {
    use super::full_app::RULES;
    let stack = Stack::open_app_with(Seed::OwnProjectWithACodeHost, saved_before_recording);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&RULES);
    // Work done in the folder since the inspection.
    std::fs::write(stack.clone.join("later.txt"), "later work\n").expect("a file");
    git(&stack.clone, &["add", "-A"]);
    git(
        &stack.clone,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-q",
            "-m",
            "Later work",
        ],
    );
    let pushed = || git(&code_host(&stack.clone), &["for-each-ref", "refs/heads"]);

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
    stack.click("[data-control='emit-local']", "Emit rules locally");
    stack.wait_text(
        "[data-control='delivery-notice:emit-local']",
        "needs the key-value check first",
    );
    assert_eq!(pushed(), "", "a refused send pushed something");

    stack.click(
        "[data-control='key-value-check-all']",
        "Check this inspection for key values",
    );
    stack.wait_text(
        "[data-control='delivery-notice:emit-local']",
        "Every inspection listed has been checked. Send again.",
    );

    stack.click("[data-control='emit-local']", "Emit rules locally");
    let waiting = std::time::Instant::now();
    while pushed().is_empty() {
        assert!(
            waiting.elapsed() < std::time::Duration::from_secs(60),
            "the send did not reach the code host. The page said:\n{}",
            stack.page_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    stack.wait_for(
        "the refusal to be gone after the send",
        "!document.querySelector(\"[data-control='delivery-notice:emit-local']\")",
    );
    stack.assert_no_model_calls();
}
