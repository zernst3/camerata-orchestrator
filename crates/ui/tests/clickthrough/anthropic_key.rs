//! #1185 (inspection ready, step A1), clicked through on the whole app (#757): the Anthropic API
//! key row is always in Settings, and the pre-flight names a missing key and links to its row.
//!
//! Fresh state, no key saved, the project on the API backend (what a new project runs on) and the
//! Chat backend left at CLI (its default). The test opens Settings and sees the key row, reads the
//! pre-flight of an inspection and sees it refuse by naming the key, follows the link to the row,
//! types a made-up key and saves it, then reads the pre-flight again: the key is no longer named
//! and **Start inspection** is on.
//!
//! The server is the one in this process, whose key store is its own empty memory store: the real
//! keychain is never read or written, and the key is made up when the test runs. No inspection is
//! started. Saving a key makes the server ask the provider for its model list once, which the
//! harness sends to the dead local address (#887); this test does not call `assert_no_model_calls`
//! for that reason, and the dead address is where it shows if it is read.
//!
//! **Step A1 of the golden path (#1192):** this test proves the step. When the golden-path test is
//! on the integration branch, its step A1 is this test's second half (from the pre-flight on).

use serde_json::json;

use super::full_app::{INSPECTION, SETTINGS};
use super::support::{get_json, made_up_secret, Seed, SeededProject, Stack};

const KEY_ROW: &str = "#credential-row-anthropic_api_key";
const KEY_INPUT: &str = "#credential-input-anthropic_api_key";
const KEY_MISSING: &str = "#preflight-key-missing";
const KEY_LINK: &str = "#preflight-key-link";
const START: &str = "#preflight-start";
/// The plan's figures: shown only when the pre-flight was made. A pre-flight that failed shows
/// none, and leaves Start on, so a Start check without them proves nothing.
const FIGURES: &str = ".preflight-figures";

/// The base project on the API backend, as a new project is, with no key saved and no spend limit
/// asked for (its engagement is the maintainer's own).
fn api_backend_no_key(project: &SeededProject) {
    let id = project.project;
    project.post(
        &format!("/api/projects/{id}/backend"),
        &json!({ "backend": "api" }),
    );
    project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": false }),
    );
    // From the setup screen: the seed's own inspection is behind a Start over (#1556).
    super::support::start_over(project);
}

/// Add the seeded repository, propose rules and press **Inspect code against selected rules**, as
/// a person does, and wait for the pre-flight to be worked out.
fn open_the_preflight(stack: &Stack) {
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight to be worked out",
        "!!document.querySelector('#inspection-preflight') \
         && !document.querySelector('.preflight-loading')",
    );
}

/// Whether the key's input is the element the page has focus in.
fn key_input_has_focus(stack: &Stack) -> bool {
    stack.js_bool(
        "!!document.activeElement && document.activeElement.id === 'credential-input-anthropic_api_key'",
    )
}

#[test]
fn the_key_row_always_shows_and_the_preflight_names_a_missing_key_and_links_to_it() {
    let stack = Stack::open_app(Seed::Base.then(api_backend_no_key));
    stack.open_project("Acme Portal", &INSPECTION);

    // 1. The row shows with the Chat backend at CLI, its default, and nothing saved.
    stack.open_screen(&SETTINGS);
    stack.wait_text(KEY_ROW, "Anthropic API Key");
    assert!(
        stack.text(KEY_ROW).contains("Not set"),
        "a fresh app has no key: {}",
        stack.text(KEY_ROW)
    );
    assert_eq!(
        stack.js_string(
            "(() => { const s = [...document.querySelectorAll('.credentials-field-section')]\
             .find(e => e.textContent.includes('Chat backend')); \
             const a = s && s.querySelector('.backend-seg-active'); \
             return a ? a.textContent.trim() : ''; })()"
        ),
        "CLI",
        "the Chat backend is at its default, CLI, and the key row shows all the same"
    );

    // 2. The pre-flight refuses by naming the key, and Start is off.
    stack.open_screen(&INSPECTION);
    open_the_preflight(&stack);
    stack.wait_text(FIGURES, "Files admitted");
    stack.wait_text(KEY_MISSING, "Anthropic API key");
    let sentence = stack.text(KEY_MISSING);
    assert!(
        sentence.contains("Nothing was sent to a model"),
        "the sentence says no model was called: {sentence}"
    );
    assert!(
        stack.js_bool(&format!("!!document.querySelector('{START}[disabled]')")),
        "Start inspection is off while the key is missing: {}",
        stack.page_text()
    );

    // 3. The link opens Settings with the row in view and the cursor in its field.
    let before = stack.mark();
    stack.click(KEY_LINK, "Anthropic API key");
    stack.wait_for_screen(&SETTINGS);
    stack.settle(before, SETTINGS.boot_reads);
    stack.wait_for(
        "the key's field to have the cursor",
        "!!document.activeElement && document.activeElement.id === 'credential-input-anthropic_api_key'",
    );
    assert!(key_input_has_focus(&stack), "the key's field has focus");

    // 4. A made-up key is typed and saved; the row shows it masked, the server holds it.
    let key = made_up_secret(&["sk", "ant", "test"]);
    stack.type_into(KEY_INPUT, "", &key);
    stack.click_in(KEY_ROW, "", ".credentials-save-btn");
    stack.wait_text(KEY_ROW, "Saved: sk-a");
    assert!(
        !stack.page_text().contains(&key),
        "the full key is never shown, only its first four characters"
    );
    let creds = get_json(&format!("{}/api/credentials", stack.server));
    let saved = creds
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["name"] == "anthropic_api_key"))
        .cloned()
        .unwrap_or_else(|| panic!("no anthropic_api_key in {creds}"));
    assert_eq!(saved["is_set"], true, "{creds}");

    // 5. The pre-flight passes that check: the key is not named and Start is on.
    stack.open_screen(&INSPECTION);
    open_the_preflight_again(&stack);
    // The pre-flight was made (its figures are shown, and it did not fail): only then do the
    // checks below say anything about the key or about Start.
    stack.wait_text(FIGURES, "Files admitted");
    assert!(
        !stack.js_bool("!!document.querySelector('.preflight-failed')"),
        "the pre-flight could not be made: {}",
        stack.page_text()
    );
    assert!(
        !stack.js_bool(&format!("!!document.querySelector('{KEY_MISSING}')")),
        "the key is saved, so the pre-flight does not name it: {}",
        stack.page_text()
    );
    assert!(
        stack.js_bool(&format!(
            "!!document.querySelector('{START}:not([disabled])')"
        )),
        "Start inspection is on once the key is saved: {}",
        stack.page_text()
    );
}

/// Press **Inspect code against selected rules** again on the Inspection screen, which the app
/// keeps its repository and proposed rules on, and wait for the pre-flight.
fn open_the_preflight_again(stack: &Stack) {
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight to be worked out",
        "!!document.querySelector('#inspection-preflight') \
         && !document.querySelector('.preflight-loading')",
    );
}
