#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #575, clicked through on the whole-app harness (#757): **Test key** in Settings, and a start
//! that the API key check refuses.
//!
//! The project is ready for an inspection with a made-up key saved. A fake Anthropic on this
//! machine answers the check, first that the key is rejected, then with an error, then that it
//! works. The test presses **Test key** and reads the answer, presses **Start inspection** and
//! reads the same sentence with no run saved, sees **Try again** only when Anthropic could not be
//! reached and presses it once the key works: the inspection starts. **Test key** is pressed with
//! the mouse and with the keyboard, **Try again** with the keyboard. The key is never on screen.
//!
//! Run it with `scripts/clickthrough.sh`, or on its own:
//! `cargo test -p camerata-ui --features liveview-review --test clickthrough_key_check`.

// The shared harness: this binary uses part of it, the other lanes use the rest.
#[allow(dead_code)]
#[path = "clickthrough/support.rs"]
mod support;

/// The whole-app server: the router in this process, with the recorded judgments in scope.
#[allow(dead_code)]
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

use std::sync::atomic::Ordering;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{get_json, made_up_secret, Screen, Seed, Stack};

/// The Inspection tab, where the seeded project lands (`full_app.rs` holds the same screens).
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

const SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: ("#credential-row-anthropic_api_key", "Anthropic API Key"),
    boot_reads: &["/api/credentials"],
};

const KEY_ROW: &str = "#credential-row-anthropic_api_key";
const TEST_KEY: &str = "#credential-test-anthropic_api_key";
const ANSWER: &str = "#credential-test-answer-anthropic_api_key";
const FAILED: &str = ".scan-job-failed-banner";
const TRY_AGAIN: &str = "#job-failed-try-again";

const REJECTED: &str = "The key was rejected. Replace it in Settings, Credentials.";
const UNREACHABLE: &str = "Could not reach Anthropic. Check your connection and try again.";

/// A fake Anthropic whose token count answers `status`.
fn anthropic(runtime: &tokio::runtime::Runtime, status: u16) -> MockServer {
    runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages/count_tokens"))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({ "input_tokens": 8 })))
            .mount(&server)
            .await;
        server
    })
}

fn saved_runs(stack: &Stack) -> usize {
    get_json(&format!("{}/api/inspections", stack.server))["inspections"]
        .as_array()
        .map_or(0, Vec::len)
}

/// Press **Inspect code against selected rules**, then **Start inspection** in the pre-flight.
fn press_start(stack: &Stack) {
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([aria-disabled]):not([disabled])')",
    );
    stack.click("#preflight-start", "Start inspection");
}

/// Press the button `selector` with the keyboard: focus, then Enter.
fn press_with_enter(stack: &Stack, selector: &str) {
    stack.wait_for(
        "the button to have the focus",
        &format!(
            "(() => {{ const b = document.querySelector('{selector}:not([disabled])'); \
             if (!b) return false; b.focus(); return document.activeElement === b; }})()"
        ),
    );
    stack.key("Enter");
}

#[test]
fn test_key_and_start_say_the_key_was_rejected_and_try_again_starts_once_it_works() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let rejects = anthropic(&runtime, 401);
    let fails = anthropic(&runtime, 500);
    let works = anthropic(&runtime, 200);

    let stack = Stack::open_app(Seed::Inspect);
    let app = stack.app_server();
    app.ask_about_the_key_at(rejects.uri());
    stack.open_project("Acme Portal", &INSPECTION);

    // 1. Settings: a made-up key is saved and Test key says it was rejected.
    stack.open_screen(&SETTINGS);
    let key = made_up_secret(&["sk", "ant", "test"]);
    stack.type_into("#credential-input-anthropic_api_key", "", &key);
    stack.click_in(KEY_ROW, "", ".credentials-save-btn");
    stack.wait_for(
        "the key to be saved and Test key to be on",
        "!!document.querySelector('#credential-test-anthropic_api_key:not([disabled])')",
    );
    stack.click(TEST_KEY, "Test key");
    stack.wait_text(ANSWER, REJECTED);
    assert_eq!(stack.text(ANSWER).trim(), REJECTED);
    assert!(!stack.page_text().contains(&key), "the key is on screen");
    //    The same button with the keyboard, while Anthropic cannot be asked.
    app.ask_about_the_key_at(fails.uri());
    press_with_enter(&stack, TEST_KEY);
    stack.wait_text(ANSWER, UNREACHABLE);
    app.ask_about_the_key_at(rejects.uri());

    // 2. Start: refused with the same sentence, no run saved and no Try again (the key has to be
    //    replaced first).
    stack.open_screen(&INSPECTION);
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    press_start(&stack);
    stack.wait_text(FAILED, REJECTED);
    assert_eq!(
        stack.text(&format!("{FAILED} .onboard-gate-h")).trim(),
        "Inspection not started"
    );
    assert_eq!(
        stack.text(&format!("{FAILED} .onboard-gate-b")).trim(),
        format!("The inspection did not start. {REJECTED}")
    );
    let try_again_shows = format!("!!document.querySelector('{TRY_AGAIN}')");
    assert!(!stack.js_bool(&try_again_shows), "{}", stack.text(FAILED));
    assert_eq!(saved_runs(&stack), 0, "no run is left behind");

    // 3. Anthropic cannot be asked: refused too, with Try again.
    app.ask_about_the_key_at(fails.uri());
    press_start(&stack);
    stack.wait_text(FAILED, UNREACHABLE);
    assert_eq!(saved_runs(&stack), 0, "no run is left behind");
    // Saving a key makes the app read the provider's model list, which `assert_no_model_calls`
    // counts, so the two seams an inspection's calls go through are read instead.
    assert_eq!(app.finder.turns.load(Ordering::SeqCst), 0, "no finder call");
    assert!(app.batches.accepted.lock().unwrap().is_empty(), "no batch");

    // 4. The same start again, once the key works: the inspection runs.
    app.ask_about_the_key_at(works.uri());
    press_with_enter(&stack, TRY_AGAIN);
    stack.wait_for(
        "the refusal to go",
        &format!("!document.querySelector('{FAILED}')"),
    );
    let started = std::time::Instant::now();
    while saved_runs(&stack) == 0 {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(120),
            "the inspection did not start: {}",
            stack.page_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    assert_eq!(saved_runs(&stack), 1, "one run is saved");
    let asked = |server: &MockServer| runtime.block_on(server.received_requests()).unwrap().len();
    assert_eq!(
        (asked(&rejects), asked(&fails), asked(&works)),
        (2, 2, 1),
        "one free call for each test and one for each start"
    );
}
