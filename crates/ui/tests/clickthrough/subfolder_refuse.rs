//! #788, the repo path rule clicked through on the whole app (PO ruling of 2026-12-05).
//!
//! - Browsing to a folder inside a repository shows the notice under the picker, naming the
//!   repository and its root; **Use <name> instead** picks the root and its row is added.
//! - Browsing to another clone of a repository another project uses asks first, naming that
//!   project; **Cancel** changes nothing: no row, and the saved local folder is the one it was.
//!
//! The seeded project "Acme Portal" has `acme/portal`, linked to the seed's clone and not
//! onboarded, so the normal rules let its root through.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{get_json, Seed, Stack};

const BROWSE: &str = "Browse for a local repo folder\u{2026}";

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

#[test]
fn a_subfolder_is_refused_with_a_notice_and_use_instead_picks_the_repository_root() {
    let stack = Stack::open_app(Seed::Base);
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
        Path::new(&saved_folder(&stack)).canonicalize().ok(),
        Some(root),
        "the root, not the subfolder, is the saved folder"
    );
    stack.assert_no_model_calls();
}

#[test]
fn another_clone_of_a_repository_a_project_uses_asks_first_and_cancel_changes_nothing() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    let before = saved_folder(&stack);
    let other = stack.data.path().join("elsewhere/acme-portal");
    copy_clone(&stack.clone, &other);

    stack.script_platform(&json!({ "folders": [other] }));
    stack.click("button", BROWSE);
    stack.wait_text(
        ".repo-path-notice",
        "This changes the local folder of acme/portal for: Acme Portal.",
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
