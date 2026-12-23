//! The worked example of a story extending the whole-app harness from its own file (#757), and the
//! test that the extension works with no change to the harness core (`support.rs`,
//! `app_server.rs`): a seed of its own (a `camerata seed-review` variant and what the story sets up
//! on top of it) and a screen of its own (the nav tab, what the screen shows, its boot reads).
//!
//! The story here is a small real one: a key saved in the app shows on Settings as set and
//! masked, and never in full.

use std::sync::OnceLock;

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{made_up_secret, Screen, Seed, SeededProject, Stack};

/// The made-up key the seed saved, kept for the test's assertion.
static SAVED_KEY: OnceLock<String> = OnceLock::new();

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, with a made-up OpenRouter key saved in the app.
    pub const WithSavedKey: Seed = Seed::variant("base").then(save_a_key);
}

/// The seed's setup: it runs once the server is up, through the server's own route.
fn save_a_key(project: &SeededProject) {
    let key = SAVED_KEY.get_or_init(|| made_up_secret(&["sk", "or", "v1"]));
    let saved = project.post(
        "/api/credentials/openrouter_api_key",
        &json!({ "value": key }),
    );
    assert_eq!(saved["ok"], true, "{saved}");
}

/// The story's screen: the in-project Settings tab, as this story reads it.
const KEYS_ON_SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".h1", "Settings"),
    boot_reads: &["/api/credentials"],
};

#[test]
fn a_story_adds_its_own_seed_and_screen_from_its_own_file() {
    let stack = Stack::open_app(Seed::WithSavedKey);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&KEYS_ON_SETTINGS);

    let key = SAVED_KEY.get().expect("the seed saved a key");
    stack.wait_text("body", "OpenRouter API Key");
    let page = stack.page_text();
    assert!(
        page.contains("OpenRouter API Key"),
        "Settings lists the key:\n{page}"
    );
    assert!(
        !page.contains(key.as_str()),
        "Settings shows a saved key in full:\n{page}"
    );
    // The server holds it as set, and only ever says it masked.
    let listed = super::support::get_json(&format!("{}/api/credentials", stack.server));
    let entry = listed
        .as_array()
        .and_then(|a| a.iter().find(|c| c["name"] == "openrouter_api_key"))
        .unwrap_or_else(|| panic!("no openrouter_api_key entry: {listed}"))
        .clone();
    assert_eq!(entry["is_set"], true, "{entry}");
    assert!(!listed.to_string().contains(key.as_str()), "{listed}");
    stack.assert_no_model_calls();
}
