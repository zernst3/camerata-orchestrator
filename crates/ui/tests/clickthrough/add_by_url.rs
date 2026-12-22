//! #1186 (inspection ready A3): add a repository by its GitHub address and clone it in the app.
//!
//! The operator opens a project's Inspection screen, types the https address of a repository,
//! presses **Clone from GitHub** and the repository joins the list. The clone comes from a remote
//! this test serves on a loopback port (`camerata_server::add_by_url::test_remote`): no network,
//! no github.com. The GitHub token is saved the way the operator saves it, on the Settings screen;
//! the remote answers `401` unless a request carries it, as GitHub does for a private repository.
//!
//! Each test asserts what the operator reads, and what is on disk afterwards: a clone that
//! failed left no folder, an existing folder is exactly as it was, and the made-up token is in no
//! file, no page text and no request address.
//!
//! The golden-path test (#1192) is not on the integration branch yet: the step this proves for it
//! is "add a repository by address" ([`a_repository_is_added_by_its_address_and_cloned_with_the_token_saved_in_settings`]).

use std::path::{Path, PathBuf};

use camerata_server::add_by_url::test_remote::{Access, TestRemote};
use camerata_server::client_source::remote::GitRemotes;
use serde_json::json;

use super::app_server::{give_next_server, NextServer};
use super::full_app::{INSPECTION, SETTINGS};
use super::support::{get_json, js_str, made_up_secret, post_json, Seed, Stack};

const ADDRESS_INPUT: &str = "[data-control='repo-address-input']";
const CLONE_BUTTON: &str = "[data-control='clone-repo-address']";
const CLONE_ERROR: &str = "[data-control='clone-error']";
const OFFER: &str = "[data-control='suggested-folder-offer']";
const OPEN_TOKEN_ROW: &str = "[data-control='open-github-token-row']";
const USE_SUGGESTED: &str = "[data-control='use-suggested-folder']";

/// The app, with `remote` as where the repositories `acme/widgets` and `acme/ghost` live and
/// `home` as the operator's home folder (where the app suggests a workspace folder).
fn open_app(remote: &TestRemote, home: &Path) -> Stack {
    let remotes = GitRemotes::default()
        .with_url("acme/widgets", &remote.url("acme", "widgets"))
        .with_url("acme/ghost", &remote.url("acme", "ghost"));
    let home = home.to_path_buf();
    let stack = Stack::open_app_with(Seed::Inspect, move |_| {
        give_next_server(NextServer {
            git_remotes: Some(remotes),
            home: Some(home),
        });
    });
    stack.open_project("Acme Portal", &INSPECTION);
    stack
}

/// Save `token` the way the Settings screen does (its GitHub Token row posts to this route).
fn save_token_in_settings(stack: &Stack, token: &str) {
    let (status, body) = post_json(
        &format!("{}/api/credentials/github_token", stack.server),
        &json!({ "value": token }),
    );
    assert_eq!(status, 200, "{body}");
    // Show the screen with it saved, so the page the operator reads is the one asserted on.
    stack.open_screen(&SETTINGS);
    stack.wait_text(".credentials-field-section", "GitHub Token");
    stack.open_screen(&INSPECTION);
}

/// Type `address` and press **Clone from GitHub**.
fn clone_from(stack: &Stack, address: &str) {
    stack.type_into(ADDRESS_INPUT, "", address);
    stack.wait_for(
        "Clone from GitHub to be on",
        &format!("!!document.querySelector(\"{CLONE_BUTTON}:not([disabled])\")"),
    );
    stack.click(CLONE_BUTTON, "");
}

/// What the operator reads under the address field once `text` is in it.
fn reads(stack: &Stack, selector: &str, text: &str) -> String {
    stack.wait_text(selector, text);
    stack.text(selector)
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// The first file under `dir` that holds `needle`.
fn file_holding(dir: &Path, needle: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = file_holding(&path, needle) {
                return Some(found);
            }
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
        {
            return Some(path);
        }
    }
    None
}

fn files() -> [(&'static str, &'static str); 2] {
    [
        ("README.md", "# Widgets\n"),
        ("src/lib.rs", "pub fn hi() {}\n"),
    ]
}

#[test]
fn a_repository_is_added_by_its_address_and_cloned_with_the_token_saved_in_settings() {
    let token = made_up_secret(&["ghp"]);
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "widgets", &files());
    let home = tempfile::tempdir().unwrap();
    let stack = open_app(&remote, home.path());
    save_token_in_settings(&stack, &token);

    // The address is typed and cloned. No workspace folder is set, so the app offers one: it
    // names the folder and has made nothing and saved nothing.
    clone_from(&stack, "https://github.com/acme/widgets");
    let suggested = home.path().join("Camerata").join("repos");
    let offer = reads(&stack, OFFER, "No workspace folder is set yet");
    assert!(
        offer.contains(&suggested.to_string_lossy().to_string()),
        "the offer names the suggested folder:\n{offer}"
    );
    assert!(offer.contains("Use this folder") && offer.contains("Choose another folder"));
    assert!(
        !home.path().join("Camerata").exists(),
        "a folder was made before it was accepted"
    );
    let settings = get_json(&format!("{}/api/settings", stack.server));
    assert!(
        settings["workspace_root"].is_null(),
        "the suggestion was saved before it was accepted: {settings}"
    );
    assert!(remote.requests().is_empty(), "GitHub was contacted first");

    // One click accepts it: the folder is made, the repository is cloned and listed.
    stack.click(USE_SUGGESTED, "");
    stack.wait_text(".onboard-repo-chip-name", "acme/widgets");
    let cloned = suggested.join("acme").join("widgets");
    stack.wait_for(
        "the confirmation",
        &format!(
            "document.body.innerText.includes({})",
            js_str(&format!("Cloned acme/widgets into {}.", cloned.display()))
        ),
    );
    assert_eq!(
        std::fs::read_to_string(cloned.join("README.md")).unwrap(),
        "# Widgets\n"
    );
    assert_eq!(
        get_json(&format!("{}/api/settings", stack.server))["workspace_root"],
        json!(suggested.to_string_lossy()),
        "accepting the folder saved it as the workspace folder"
    );

    // The token went to GitHub's question and nowhere else.
    assert!(
        remote.requests().iter().any(|r| r.authorization.is_some()),
        "the token was never offered"
    );
    for request in remote.requests() {
        assert!(
            !request.target.contains(&token) && !request.other_headers.contains(&token),
            "the token is in a request address or header: {request:?}"
        );
    }
    let config = std::fs::read_to_string(cloned.join(".git/config")).unwrap();
    assert!(
        config.contains(&format!("url = {}", remote.url("acme", "widgets")))
            && !config.contains('@'),
        "the clone's remote is the plain address:\n{config}"
    );
    assert_eq!(
        file_holding(home.path(), &token),
        None,
        "the token is in a file"
    );
    assert_eq!(
        file_holding(stack.data.path(), &token),
        None,
        "the token is in the app's data folder"
    );
    assert!(
        !stack.page_text().contains(&token),
        "the token is on the screen"
    );
    stack.assert_no_model_calls();
}

/// The first clone fails after **Use this folder** (no token is saved yet). The operator saves the
/// token as the sentence says and presses **Clone from GitHub** again: that press clones.
#[test]
fn the_press_after_a_failed_first_clone_clones_into_the_accepted_folder() {
    let token = made_up_secret(&["ghp"]);
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "widgets", &files());
    let home = tempfile::tempdir().unwrap();
    let stack = open_app(&remote, home.path());
    let suggested = home.path().join("Camerata").join("repos");

    clone_from(&stack, "https://github.com/acme/widgets");
    reads(&stack, OFFER, "No workspace folder is set yet");
    stack.click(USE_SUGGESTED, "");
    reads(&stack, CLONE_ERROR, "no GitHub token is saved");
    save_token_in_settings(&stack, &token);

    clone_from(&stack, "https://github.com/acme/widgets");
    stack.wait_text(".onboard-repo-chip-name", "acme/widgets");
    assert_eq!(
        std::fs::read_to_string(suggested.join("acme/widgets/README.md")).unwrap(),
        "# Widgets\n"
    );
    stack.assert_no_model_calls();
}

#[test]
fn each_way_the_clone_can_fail_says_so_and_leaves_nothing_behind() {
    let good = made_up_secret(&["ghp"]);
    let mut remote = TestRemote::start(Access::Token(good.clone()));
    remote.add_repo("acme", "widgets", &files());
    let home = tempfile::tempdir().unwrap();
    let stack = open_app(&remote, home.path());
    // A workspace folder is set, so each failure is the clone's own.
    let workspace = tempfile::tempdir().unwrap();
    let (status, _) = post_json(
        &format!("{}/api/settings/workspace", stack.server),
        &json!({ "path": workspace.path() }),
    );
    assert_eq!(status, 200);
    let nothing_left = |what: &str| {
        assert_eq!(
            names(workspace.path()),
            Vec::<String>::new(),
            "a folder was left behind after {what}"
        );
    };

    // A wrong or unknown address: the sentence names what to type instead, and GitHub is not asked.
    clone_from(&stack, "http://github.com/acme/widgets");
    let said = reads(&stack, CLONE_ERROR, "Only https addresses can be added");
    assert!(said.contains("https://github.com/acme/portal"), "{said}");
    clone_from(&stack, "https://gitlab.com/acme/widgets");
    reads(&stack, CLONE_ERROR, "Only repositories on github.com");
    clone_from(&stack, "https://github.com/acme");
    reads(&stack, CLONE_ERROR, "does not name one repository");
    let pasted = format!("https://x-access-token:{good}@github.com/acme/widgets");
    clone_from(&stack, &pasted);
    let said = reads(&stack, CLONE_ERROR, "Remove that part");
    assert!(!said.contains(&good), "a pasted token was repeated: {said}");
    assert!(
        !stack.page_text().contains(&good),
        "a pasted token is shown"
    );
    assert!(
        remote.requests().is_empty(),
        "a refused address reached GitHub"
    );

    // No token saved, and GitHub asks for one.
    clone_from(&stack, "https://github.com/acme/widgets");
    let said = reads(&stack, CLONE_ERROR, "no GitHub token is saved");
    assert!(said.contains("Settings"), "{said}");
    nothing_left("a clone with no token");
    // The sentence comes with a button that opens Settings, where the token is saved.
    stack.click(OPEN_TOKEN_ROW, "");
    stack.wait_text(".credentials-field-section", "GitHub Token");
    stack.wait_for(
        "the GitHub Token field to have the focus",
        "!!document.activeElement && document.activeElement.id === 'credential-input-github_token'",
    );
    stack.open_screen(&INSPECTION);

    // A token GitHub does not accept: named, never shown.
    let wrong = made_up_secret(&["ghp"]);
    save_token_in_settings(&stack, &wrong);
    clone_from(&stack, "https://github.com/acme/widgets");
    let said = reads(&stack, CLONE_ERROR, "did not accept the saved token");
    assert!(said.contains("Replace it in Settings"), "{said}");
    assert!(
        !stack.page_text().contains(&wrong),
        "the rejected token is shown"
    );
    nothing_left("a token GitHub did not accept");

    // The right token, a repository the token cannot see.
    save_token_in_settings(&stack, &good);
    clone_from(&stack, "https://github.com/acme/ghost");
    let said = reads(&stack, CLONE_ERROR, "has no repository acme/ghost");
    assert!(said.contains("the saved token cannot see it"), "{said}");
    nothing_left("a repository that is not there");

    // A destination that already exists: refused, and exactly as it was.
    let existing = workspace.path().join("acme").join("widgets");
    std::fs::create_dir_all(existing.join("notes")).unwrap();
    std::fs::write(existing.join("notes/mine.txt"), "the operator's own work\n").unwrap();
    clone_from(&stack, "https://github.com/acme/widgets");
    let said = reads(&stack, CLONE_ERROR, "already exists");
    assert!(said.contains("nothing was changed"), "{said}");
    assert_eq!(
        std::fs::read_to_string(existing.join("notes/mine.txt")).unwrap(),
        "the operator's own work\n"
    );
    assert_eq!(names(&existing), ["notes"], "the folder was touched");
    assert_eq!(names(&workspace.path().join("acme")), ["widgets"]);
    std::fs::remove_dir_all(workspace.path().join("acme")).unwrap();

    // The network fails.
    remote.stop();
    clone_from(&stack, "https://github.com/acme/widgets");
    let said = reads(&stack, CLONE_ERROR, "connection to GitHub failed");
    assert!(said.contains("nothing was changed"), "{said}");
    nothing_left("a network failure");

    // None of it listed a repository, and the token is in no file.
    assert!(!stack.text(".onboard-repos-empty").trim().is_empty());
    assert_eq!(file_holding(workspace.path(), &good), None);
    assert_eq!(file_holding(stack.data.path(), &good), None);
    assert_eq!(file_holding(stack.data.path(), &wrong), None);
    stack.assert_no_model_calls();
}
