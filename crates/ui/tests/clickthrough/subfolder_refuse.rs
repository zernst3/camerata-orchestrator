//! #788, the repo path rule clicked through on the whole app (PO ruling of 2026-12-05).
//!
//! - Browsing to a folder inside a repository shows the notice under the picker, naming the
//!   repository and its root; **Use <name> instead** picks the root and its row is added.
//! - Browsing to another clone of a repository another project uses asks first, naming only that
//!   project (not the open one); **Cancel** changes nothing: no row, and the saved local folder is
//!   the one it was.
//! - The readiness gate's **Select existing clone…** asks the same way when the saved folder is
//!   gone: **Cancel** links nothing, **Change for all** links the clone picked.
//!
//! The seeded project "Acme Portal" has `acme/portal`, linked to the seed's clone and not
//! onboarded, so the normal rules let its root through. A second project, "Example Client Ltd
//! Portal", is made with `acme/portal` where a test needs another project that uses it.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{get_json, post_json, Screen, Seed, SeededProject, Stack};

const BROWSE: &str = "Browse for a local repo folder\u{2026}";
/// The second project that has `acme/portal`.
const OTHER_PROJECT: &str = "Example Client Ltd Portal";

/// Make [`OTHER_PROJECT`] with `acme/portal`, through the app's own API.
fn second_project(server: &str) {
    let (status, body) = post_json(
        &format!("{server}/api/projects"),
        &json!({ "name": OTHER_PROJECT, "repos": ["acme/portal"] }),
    );
    assert_eq!(status, 200, "{body}");
}

/// The folder the server names as the clone's root (symlinks resolved, as git resolves them).
fn root_of(clone: &Path) -> PathBuf {
    std::fs::canonicalize(clone).expect("the seeded clone is on disk")
}

/// The saved local folder of `acme/portal`, as the server resolves it for the project.
fn saved_folder(stack: &Stack) -> String {
    let health = get_json(&format!("{}/repo-health", stack.api));
    health["repos"]
        .as_array()
        .and_then(|repos| repos.iter().find(|r| r["repo"] == "acme/portal"))
        .and_then(|r| r["path"].as_str())
        .unwrap_or_else(|| panic!("acme/portal has no saved folder: {health}"))
        .to_string()
}

/// A second clone of `acme/portal` at `to`: a copy of the seed's, origin and all.
fn copy_clone(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("the clone reads") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a type").is_dir() {
            copy_clone(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("a copy");
        }
    }
}

/// The base seed from the setup screen: its own inspection is behind a Start over (#1556), so the
/// repository list starts empty.
const FROM_SETUP: Seed = Seed::variant("base").then(super::support::start_over);

#[test]
fn a_subfolder_is_refused_with_a_notice_and_use_instead_picks_the_repository_root() {
    let stack = Stack::open_app(FROM_SETUP);
    stack.open_project("Acme Portal", &INSPECTION);
    let picked = stack.clone.join("docs/notes");
    std::fs::create_dir_all(&picked).expect("a subfolder");
    let root = root_of(&stack.clone);

    stack.script_platform(&json!({ "folders": [picked] }));
    stack.click("button", BROWSE);
    let notice = format!(
        "This folder is inside the repository acme/portal ({}). Pick the repository's own folder.",
        root.display()
    );
    stack.wait_text(".repo-path-notice", &notice);
    assert!(
        stack.js_bool("document.querySelector('.onboard-repo-chip-name') === null"),
        "a refused folder added a row"
    );

    stack.click(".repo-path-notice button", "Use acme/portal instead");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.wait_for(
        "the notice to go",
        "document.querySelector('.repo-path-notice') === null",
    );
    assert_eq!(
        Path::new(&saved_folder(&stack))
            .canonicalize()
            .expect("the saved folder is on disk"),
        root,
        "the root, not the subfolder, is the saved folder"
    );
    stack.assert_no_model_calls();
}

#[test]
fn another_clone_of_a_repository_another_project_uses_asks_first_and_cancel_changes_nothing() {
    let stack = Stack::open_app(FROM_SETUP);
    stack.open_project("Acme Portal", &INSPECTION);
    second_project(&stack.server);
    // Making a project opens it on the server. The page is still on Acme Portal, and the server
    // refuses a pick for a project that is not the open one, so open Acme Portal again.
    let (status, body) = post_json(
        &format!("{}/api/projects/active", stack.server),
        &json!({ "id": stack.project }),
    );
    assert_eq!(status, 200, "Acme Portal is made the open project: {body}");
    let before = saved_folder(&stack);
    let other = stack.data.path().join("elsewhere/acme-portal");
    copy_clone(&stack.clone, &other);

    stack.script_platform(&json!({ "folders": [other] }));
    stack.click("button", BROWSE);
    // Only the other project is named: the open project is the one the pick is for.
    stack.wait_text(
        ".repo-path-notice",
        "This changes the local folder of acme/portal for: Example Client Ltd Portal.",
    );
    stack.click(".repo-path-notice button", "Cancel");
    stack.wait_for(
        "the confirm to go",
        "document.querySelector('.repo-path-notice') === null",
    );
    assert!(
        stack.js_bool("document.querySelector('.onboard-repo-chip-name') === null"),
        "Cancel added the row"
    );
    assert_eq!(
        saved_folder(&stack),
        before,
        "Cancel changed the saved folder"
    );
    stack.assert_no_model_calls();
}

/// A project made with no repositories, the way the Projects home makes it: it lists none until
/// something adds them (#1160).
const INSPECTED_ONLY: &str = "Smoke AI";

/// Wait until the server holds a saved draft of the open project that lists `repo` (the scan
/// results screen saves it a moment after the scan lands).
fn wait_for_saved_draft_of(stack: &Stack, repo: &str) {
    let start = std::time::Instant::now();
    loop {
        let draft = get_json(&format!("{}/api/onboard/draft", stack.server));
        let listed = draft["scan"]["repos"]
            .as_array()
            .is_some_and(|repos| repos.iter().any(|r| r == repo));
        if listed {
            return;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(30),
            "the draft never listed {repo}: {draft}"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
fn a_project_that_scanned_the_repository_is_named_in_the_confirm_though_it_lists_no_repos() {
    // #1160. The second project goes through the real Inspection screen: Browse to the
    // repository's folder, then Propose rules (the scan; its results screen saves the draft). It
    // lists no repos. Then, in Acme Portal, picking another clone asks first, naming it.
    let stack = Stack::open_app(Seed::Inspect);
    let (status, body) = post_json(
        &format!("{}/api/projects", stack.server),
        &json!({ "name": INSPECTED_ONLY, "repos": [] }),
    );
    assert_eq!(status, 200, "{body}");
    stack.reload();
    stack.open_project(INSPECTED_ONLY, &INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.wait_text(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    wait_for_saved_draft_of(&stack, "acme/portal");

    // Back to Projects and into Acme Portal, which has the same repository.
    stack.click(".cockpit-nav-tab", "\u{2190} Projects");
    stack.open_project("Acme Portal", &INSPECTION);
    let before = saved_folder(&stack);
    let other = stack.data.path().join("elsewhere/acme-portal");
    copy_clone(&stack.clone, &other);

    stack.script_platform(&json!({ "folders": [other] }));
    stack.click("button", BROWSE);
    stack.wait_text(
        ".repo-path-notice",
        &format!("This changes the local folder of acme/portal for: {INSPECTED_ONLY}."),
    );
    assert_eq!(
        saved_folder(&stack),
        before,
        "the folder changed before the confirm"
    );
    stack.click(".repo-path-notice button", "Change for all");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    assert_eq!(
        Path::new(&saved_folder(&stack))
            .canonicalize()
            .expect("the saved folder is on disk"),
        root_of(&other),
        "Change for all saved the clone picked"
    );
    stack.assert_no_model_calls();
}

// ── The readiness gate: **Select existing clone…** ──────────────────────────────────────────

/// The project, paused: the seed's clone was moved away (an unplugged drive, say), so the saved
/// folder of `acme/portal` is gone for every project that uses it.
const PAUSED: Screen = Screen {
    tab: "Inspection",
    shows: (
        ".readiness-modal .rule-modal-id",
        "Link this project's repo",
    ),
    boot_reads: &["/readiness"],
};

/// Where [`moved_away`] puts the seed's clone.
fn moved_clone(data: &Path) -> PathBuf {
    data.join("moved/acme-portal")
}

/// The seed with a second project that has `acme/portal`, and the seed's clone moved away.
fn moved_away(project: &SeededProject) {
    second_project(project.server);
    let to = moved_clone(project.data);
    std::fs::create_dir_all(to.parent().expect("a parent")).expect("a folder");
    std::fs::rename(project.clone, &to).expect("the clone moves");
}

const MOVED: Seed = Seed::variant("base").then(moved_away);
const SELECT_EXISTING: &str = "Select existing clone\u{2026}";

/// The saved local folder of `acme/portal`, as the server holds it.
fn saved_setting(stack: &Stack) -> String {
    let health = get_json(&format!("{}/repo-health", stack.api));
    health["repos"]
        .as_array()
        .and_then(|repos| repos.iter().find(|r| r["repo"] == "acme/portal"))
        .map(|r| r["path"].as_str().unwrap_or_default().to_string())
        .unwrap_or_else(|| panic!("acme/portal is not in the project: {health}"))
}

#[test]
fn the_readiness_gate_asks_before_it_links_a_clone_another_project_uses() {
    let stack = Stack::open_app(MOVED);
    stack.open_project("Acme Portal", &PAUSED);
    let before = saved_setting(&stack);
    let moved = moved_clone(stack.data.path());
    let confirm = "This changes the local folder of acme/portal for: Example Client Ltd Portal.";

    // **Cancel**: the modal stays, nothing is linked.
    stack.script_platform(&json!({ "folders": [moved] }));
    stack.click(".readiness-modal button", SELECT_EXISTING);
    stack.wait_text(".readiness-modal .repo-path-notice", confirm);
    stack.click(".readiness-modal .repo-path-notice button", "Cancel");
    stack.wait_for(
        "the confirm to go",
        "document.querySelector('.readiness-modal .repo-path-notice') === null",
    );
    assert!(
        stack.js_bool("document.querySelector('.readiness-modal') !== null"),
        "Cancel closed the modal"
    );
    assert_eq!(
        saved_setting(&stack),
        before,
        "Cancel changed the saved folder"
    );

    // **Change for all**: the clone picked is linked, and the project is no longer paused.
    stack.script_platform(&json!({ "folders": [moved] }));
    stack.click(".readiness-modal button", SELECT_EXISTING);
    stack.wait_text(".readiness-modal .repo-path-notice", confirm);
    stack.click(
        ".readiness-modal .repo-path-notice button",
        "Change for all",
    );
    stack.wait_for(
        "the modal to close",
        "document.querySelector('.readiness-modal') === null",
    );
    assert_eq!(
        Path::new(&saved_setting(&stack))
            .canonicalize()
            .expect("the saved folder is on disk"),
        moved.canonicalize().expect("the moved clone is on disk"),
        "Change for all saved the clone picked"
    );
    stack.assert_no_model_calls();
}
