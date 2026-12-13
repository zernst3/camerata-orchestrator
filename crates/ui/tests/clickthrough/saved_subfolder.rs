//! #834, a saved local folder that is not its repository's root, clicked through on the whole app.
//!
//! Before #788 a folder picked inside a repository could be saved as that repository's local
//! folder. The seed's store is changed before the server starts so `acme/portal`'s saved folder is
//! `docs/notes` inside the seed's clone, as such a build left it (the app's routes refuse to save
//! one now). Then:
//!
//! - opening the project pauses it, and the **Link this project's repo** dialog names the saved
//!   folder and the root (a paused project shows no tab's view, so this dialog is where it is
//!   fixed; the repo health panel's own **Resolve…** is covered by its real-component test);
//! - **Select existing clone…** with the root asks first, naming the other project that has
//!   `acme/portal`, and **Change for all** saves the root: the project is no longer paused and
//!   Rules, repo health shows every repo path resolving.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::full_app::RULES;
use super::support::{get_json, post_json, Screen, Seed, Stack};

/// The second project that has `acme/portal`.
const OTHER_PROJECT: &str = "Example Client Ltd Portal";
/// The folder inside the seed's clone that is saved as `acme/portal`'s local folder.
const SUBFOLDER: &str = "docs/notes";

/// The project, paused: its saved folder is not its repository's root.
const PAUSED: Screen = Screen {
    tab: "Inspection",
    shows: (
        ".readiness-modal .rule-modal-id",
        "Link this project's repo",
    ),
    boot_reads: &["/readiness"],
};

/// Save `docs/notes` inside the seed's clone as `acme/portal`'s local folder, straight into the
/// seeded settings, before the server reads them.
fn save_subfolder(data_dir: &Path) {
    let file = data_dir.join("camerata/settings.json");
    let mut settings: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("the seeded settings"))
            .expect("the settings are JSON");
    let clone = settings["repo_paths"]["acme/portal"]
        .as_str()
        .expect("the seed saved the clone of acme/portal")
        .to_string();
    let sub = Path::new(&clone).join(SUBFOLDER);
    std::fs::create_dir_all(&sub).expect("a subfolder");
    settings["repo_paths"]["acme/portal"] = json!(sub);
    std::fs::write(&file, settings.to_string()).expect("the settings are written");
}

/// The repo health row of `acme/portal`, as the server answers it.
fn health_row(stack: &Stack) -> Value {
    let health = get_json(&format!("{}/repo-health", stack.api));
    health["repos"]
        .as_array()
        .and_then(|repos| repos.iter().find(|r| r["repo"] == "acme/portal"))
        .cloned()
        .unwrap_or_else(|| panic!("acme/portal is not in the project: {health}"))
}

#[test]
fn a_saved_subfolder_pauses_the_project_naming_the_root_and_linking_the_root_asks_first() {
    let stack = Stack::open_app_with(Seed::Base, save_subfolder);
    let root: PathBuf = std::fs::canonicalize(&stack.clone).expect("the seeded clone is on disk");
    let sub = Path::new(
        &health_row(&stack)["path"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
    .to_path_buf();
    assert!(sub.ends_with(SUBFOLDER), "the subfolder is saved: {sub:?}");

    // Opening the project pauses it, and the modal says why.
    stack.open_project("Acme Portal", &PAUSED);
    let line = format!(
        "The saved folder {} is inside the repository at {}, not its root.",
        sub.display(),
        root.display()
    );
    stack.wait_text(".readiness-modal .readiness-repo-not-root", &line);

    // Another project has acme/portal, so changing its folder asks first.
    make_project(
        &stack,
        json!({ "name": OTHER_PROJECT, "repos": ["acme/portal"] }),
    );
    reopen_acme_portal(&stack);

    link_root_asks_then_changes_for_all(&stack, &root, &sub);
}

/// Make a project (a `POST /api/projects` body), which opens it on the server; its id.
fn make_project(stack: &Stack, project: Value) -> String {
    let (status, body) = post_json(&format!("{}/api/projects", stack.server), &project);
    assert_eq!(status, 200, "{body}");
    let made: Value = serde_json::from_str(&body).expect("the project is answered as JSON");
    made["project"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no project id: {body}"))
        .to_string()
}

/// The page is still on Acme Portal, so open Acme Portal on the server again.
fn reopen_acme_portal(stack: &Stack) {
    let (status, body) = post_json(
        &format!("{}/api/projects/active", stack.server),
        &json!({ "id": stack.project }),
    );
    assert_eq!(status, 200, "Acme Portal is made the open project: {body}");
}

/// Select existing clone… with `root` asks first, naming `OTHER_PROJECT`, and saves nothing; then
/// **Change for all** saves the root, the project is no longer paused and every repo path resolves.
fn link_root_asks_then_changes_for_all(stack: &Stack, root: &Path, sub: &Path) {
    // Select existing clone… with the root asks first; Change for all saves it.
    stack.script_platform(&json!({ "folders": [root] }));
    stack.click(".readiness-modal button", "Select existing clone\u{2026}");
    stack.wait_text(
        ".readiness-modal .repo-path-notice",
        &format!("This changes the local folder of acme/portal for: {OTHER_PROJECT}."),
    );
    assert_eq!(
        health_row(stack)["path"].as_str(),
        Some(sub.to_string_lossy().as_ref()),
        "nothing is saved before the confirm"
    );
    stack.click(
        ".readiness-modal .repo-path-notice button",
        "Change for all",
    );
    stack.wait_for(
        "the modal to close",
        "document.querySelector('.readiness-modal') === null",
    );

    // The project is no longer paused: Rules, repo health shows every repo path resolving.
    stack.open_screen(&RULES);
    stack.wait_text(".repo-health-ok", "All 1 repo path(s) resolve");
    let row = health_row(stack);
    assert_eq!(row["resolved"], true, "{row}");
    assert_eq!(
        Path::new(row["path"].as_str().unwrap_or_default())
            .canonicalize()
            .expect("the saved folder is on disk"),
        root,
        "the root, not the subfolder, is the saved folder"
    );
    stack.assert_no_model_calls();
}

#[test]
fn a_project_that_only_added_the_repository_on_the_inspection_screen_is_named_in_the_confirm() {
    // #1160: a project made on the Inspection screen lists no repos (`repos: []`); the repository
    // is in its saved draft only. Selecting the clone's root in Acme Portal still asks first,
    // naming that project, and nothing is saved before **Change for all**.
    let stack = Stack::open_app_with(Seed::Base, save_subfolder);
    let root: PathBuf = std::fs::canonicalize(&stack.clone).expect("the seeded clone is on disk");
    let sub = Path::new(health_row(&stack)["path"].as_str().unwrap_or_default()).to_path_buf();
    stack.open_project("Acme Portal", &PAUSED);

    // The new project is the open one on the server, so its draft is what the Inspection screen
    // saves when the repository is added there.
    make_project(&stack, json!({ "name": OTHER_PROJECT, "repos": [] }));
    let (status, body) = post_json(
        &format!("{}/api/onboard/draft", stack.server),
        &json!({ "scan": { "repos": ["acme/portal"] }, "audit": null }),
    );
    assert_eq!(status, 200, "{body}");
    reopen_acme_portal(&stack);

    link_root_asks_then_changes_for_all(&stack, &root, &sub);
}
