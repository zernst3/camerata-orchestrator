//! #1193, step A5: the inspection settings, each one changed on the Inspection screen as the
//! operator does and kept after a reload: the finder and its models, where it runs, client
//! engagement, the exclusions, the client name (with its "Client name saved" toast), then the
//! run's own controls (checks, run mode, spend limit).
//!
//! A placeholder on this path ("takes effect when #N lands") is hidden or says plainly that it
//! does nothing yet: the Inspection screen shows no such words.

use crate::full_app::INSPECTION;
use crate::support::{get_json, js_str, Seed, Stack};

const CLIENT: &str = "Example Client Ltd";

/// Pick the first option of the select `selector` that is not the current one and not blank,
/// fire `change` as the browser does, and return the value picked.
fn pick_other_option(stack: &Stack, selector: &str) -> String {
    stack.js_string(&format!(
        "(() => {{ const s = document.querySelector({}); \
           const o = [...s.options].find(o => o.value && o.value !== s.value); \
           if (!o) return ''; s.value = o.value; \
           s.dispatchEvent(new Event('change', {{ bubbles: true }})); return o.value; }})()",
        js_str(selector)
    ))
}

/// The text of the settings row whose label contains `label`.
fn row_text(stack: &Stack, label: &str) -> String {
    stack.js_string(&format!(
        "(T.find('.inspection-settings-row', {}) || {{ textContent: '' }}).textContent",
        js_str(label)
    ))
}

/// The value the select `selector` shows now.
fn select_value(stack: &Stack, selector: &str) -> String {
    stack.js_string(&format!(
        "document.querySelector({}).value",
        js_str(selector)
    ))
}

#[test]
fn every_inspection_setting_saves_says_so_and_is_kept_after_a_reload() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_settings();
    stack.wait_for(
        "the Inspection settings to load",
        "!!document.querySelector('#is-model-finder_model')",
    );

    // The sections and the model rows of the Agent finder, as the operator reads them.
    let page = stack.page_text();
    for heading in [
        "Finder and models",
        "Where it runs",
        "Engagement",
        "Each run",
    ] {
        assert!(page.contains(heading), "the settings show {heading:?}");
    }
    for row in [
        "Finder",
        "Finder model",
        "Rule index",
        "Group review model",
        "Fix model",
        "Rule fit model",
        "Duplicate check model",
        "Clone judge model",
        "Chat model",
    ] {
        assert!(
            stack.js_bool(&format!(
                "T.has('.inspection-settings-row .audit-model-label', {})",
                js_str(row)
            )),
            "the settings show a {row:?} row"
        );
    }

    // Models: a model row saves on change and says "Saved" beside it.
    let mark = stack.mark();
    let finder_model = pick_other_option(&stack, "#is-model-finder_model");
    assert!(
        !finder_model.is_empty(),
        "the registry offers another model"
    );
    stack.wait_for(
        "Saved beside the Finder model row",
        "T.find('.inspection-settings-row', 'Finder model') && \
         T.find('.inspection-settings-row', 'Finder model').textContent.includes('Saved')",
    );
    assert!(
        stack
            .requests_since(mark)
            .iter()
            .any(|r| r.method == "POST" && r.path().ends_with("/step-models")),
        "the pick was sent to the server"
    );
    assert_eq!(select_value(&stack, "#is-model-finder_model"), finder_model);

    // The rows only the Engine choice uses are hidden until asked for, and then say they are not
    // used by the Agent finder.
    assert!(
        stack.js_bool("!document.querySelector('#is-model-audit')"),
        "the Scan model row is not shown for the Agent finder"
    );
    stack.click("#is-reveal-unused", "");
    stack.wait_for(
        "the unused rows",
        "!!document.querySelector('#is-model-audit')",
    );
    assert!(
        row_text(&stack, "Scan model").contains("not used by the Agent finder"),
        "an unused row says so: {}",
        row_text(&stack, "Scan model")
    );

    // Where it runs: the backend flips to CLI and back, each with its toast and its line.
    stack.click("#backend-seg-CLI", "");
    stack.wait_toast("Backend set to CLI for this project.");
    assert!(stack
        .text(".backend-editor")
        .contains("CLI selected. Runs on your Claude Code subscription."));
    // Client engagement on with the CLI backend is a conflict, said at once and in plain words.
    stack.click("#client-engagement-toggle", "");
    stack.wait_for(
        "the conflict line",
        "T.has('.inspection-settings-conflict', 'A client engagement runs on the API only')",
    );
    assert!(stack
        .text(".client-engagement-editor")
        .contains("On. Client work runs only on the Anthropic API with Claude models"));
    // Back to the API: the conflict goes.
    stack.click("#backend-seg-API", "");
    stack.wait_toast("Backend set to API for this project.");
    stack.wait_for(
        "the conflict line to go",
        "!T.has('.inspection-settings-conflict', '')",
    );
    assert!(stack
        .text(".backend-editor")
        .contains("API selected. Runs on the Anthropic API."));

    // Exclusions: a pattern that matches no file is saved and said to refuse a start; one that
    // matches a file is saved clean.
    stack.enter("#scan-exclusions-text", "portal/no-such-folder/**");
    stack.click("#scan-exclusions-save", "Save list");
    stack.wait_for(
        "the pattern that matches no file",
        "T.has('.scan-exclusions-editor .review-settings-bad', 'matches no file, so a start is refused')",
    );
    assert!(stack
        .text(".scan-exclusions-editor")
        .contains("portal/no-such-folder/**"));
    stack.clear_field("#scan-exclusions-text");
    stack.click("#scan-exclusions-save", "Save list");
    stack.wait_for(
        "the cleared list to be saved",
        "!T.has('.scan-exclusions-editor .review-settings-bad', 'matches no file')",
    );

    // The client name: the seeded one is shown; a new one is typed, saved when the field is left
    // and said in a toast.
    assert_eq!(
        stack.js_string("document.querySelector('#inspection-client-name').value"),
        "Acme Corporation",
        "the field shows the name the project holds"
    );
    stack.enter("#inspection-client-name", CLIENT);
    stack.key("Tab");
    stack.wait_toast("Client name saved.");
    let project = get_json(&format!("{}/api/projects", stack.server))
        .as_array()
        .and_then(|all| {
            all.iter()
                .find(|p| p["id"] == stack.project.as_str())
                .cloned()
        })
        .expect("the server lists the project");
    assert_eq!(project["client_name"], CLIENT, "{project}");

    // Reload the app: every change is read back from the server.
    stack.reload();
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_settings();
    stack.wait_for(
        "the Inspection settings to load",
        "!!document.querySelector('#is-model-finder_model') && \
         !!document.querySelector('#inspection-client-name')",
    );
    assert_eq!(select_value(&stack, "#is-model-finder_model"), finder_model);
    assert_eq!(
        stack.js_string("document.querySelector('#inspection-client-name').value"),
        CLIENT
    );
    assert!(stack.js_bool("document.querySelector('#client-engagement-toggle').checked"));
    assert!(stack
        .text(".backend-editor")
        .contains("API selected. Runs on the Anthropic API."));

    // The run's own controls come with the proposed rules: checks, spend limit (and run mode,
    // for the Engine choice).
    stack.close_settings();
    stack.propose_rules();
    stack.open_settings();
    stack.wait_for(
        "the run block",
        "!!document.querySelector('#inspection-run')",
    );
    let options = stack.js_string(
        "[...document.querySelectorAll('#inspection-checks option')].map(o => o.textContent.trim()).join('|')",
    );
    assert_eq!(
        options,
        "All checks|AI review only|Deterministic checks only"
    );
    stack.js(
        "(() => { const s = document.querySelector('#inspection-checks'); s.value = 'deterministic'; \
         s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()",
    );
    stack.wait_for(
        "the line for checks with no model",
        "T.has('#inspection-run .audit-model-hint', 'Calls no model and costs nothing.')",
    );
    stack.enter("#inspection-spend-limit", "12.5");
    // The block is redrawn while the checks picked above are read again. A redraw that was on its
    // way when the limit was typed empties the field until the typed text comes back, so the
    // field is read once it has kept its text for half a second.
    stack.wait_for(
        "the spend limit to stay in its field",
        "(() => { const field = document.querySelector('#inspection-spend-limit'); \
           const now = performance.now(); \
           if (field.value !== '12.5') { delete field.keptSince; return false; } \
           field.keptSince = field.keptSince || now; \
           return now - field.keptSince > 500; })()",
    );
    assert_eq!(
        stack.js_string("document.querySelector('#inspection-spend-limit').value"),
        "12.5"
    );
    // Run mode belongs to the Engine choice: not shown for the Agent choice.
    assert!(stack.js_bool("!document.querySelector('#inspection-run-mode')"));
    stack.close_settings();
    stack.wait_text(".this-run-line", "Deterministic checks only");
    stack.open_settings();
    stack.wait_for(
        "the settings to be read again",
        "!!document.querySelector('#is-model-finder_model')",
    );

    // No placeholder on this path: nothing on the Inspection screen says a setting takes effect
    // later or does nothing yet.
    let page = stack.page_text().to_lowercase();
    for word in ["lands.", "not wired", "coming soon", "placeholder", "todo"] {
        assert!(
            !page.contains(word),
            "the Inspection screen shows a placeholder: {word:?}"
        );
    }
    stack.assert_no_model_calls();
}
