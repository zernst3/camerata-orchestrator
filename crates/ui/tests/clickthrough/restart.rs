//! #974: the whole app quits and starts again on the same data folder, so a flow can prove what the
//! server kept on disk and not only what the browser asks for again.

use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;

use camerata_server::llm::{Backend, Llm, LlmRequest, LlmResponse};
use serde_json::json;
use serial_test::serial;

use super::app_server::AppServer;
use super::full_app::INSPECTION;
use super::support::{get_json, made_up_secret, post_json, serial, Seed, Stack};

/// The Rule index row's select in Inspection settings (#787).
const ROW: &str = "#is-model-finder_rule_index";

/// Whether a process `pid` exists, by the shell's own `kill`.
fn runs(pid: u32) -> bool {
    // not a Camerata binary: the shell.
    Command::new("/bin/sh")
        .args(["-c", &format!("kill -0 {pid}")])
        .stderr(Stdio::null())
        .status()
        .expect("the shell runs")
        .success()
}

#[test]
fn a_setting_saved_before_a_restart_is_read_back_from_a_new_server() {
    let stack = Stack::open_app(Seed::AgentFinder);
    let (first_server, first_app) = (stack.app_server().alive(), stack.liveview_pid());
    assert!(first_server.upgrade().is_some() && runs(first_app));
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_for(
        "the Rule index row to read Off",
        &format!(
            "document.querySelector('{ROW}') && document.querySelector('{ROW}').value === 'off'"
        ),
    );
    stack.js(&format!(
        "(() => {{ const s = T.find('{ROW}'); s.value = 'on'; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()"
    ));
    stack.wait_text(".inspection-settings-saved", "Saved");
    let before = stack.requests();

    stack.restart_app();

    assert!(
        first_server.upgrade().is_none(),
        "nothing of the first server is left running"
    );
    assert!(!runs(first_app), "the first liveview build is gone");
    assert!(
        stack.app_server().alive().upgrade().is_some() && runs(stack.liveview_pid()),
        "a new server and a new liveview build run"
    );
    let project = get_json(&format!("{}/api/projects/active", stack.server));
    assert_eq!(
        project["review"]["finder_rule_index"],
        json!(true),
        "the new server read the setting from disk: {project}"
    );
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_for(
        "the Rule index row to read On",
        &format!(
            "document.querySelector('{ROW}') && document.querySelector('{ROW}').value === 'on'"
        ),
    );
    assert_eq!(
        stack.requests().get(..before.len()),
        Some(before.as_slice()),
        "the request log carries over"
    );
    stack.assert_no_model_calls();
}

/// A server on empty stores of its own: what a test of the server alone needs.
fn a_server() -> (tempfile::TempDir, AppServer) {
    let dirs = tempfile::tempdir().expect("a temp folder");
    let (data, state) = (dirs.path().join("seed"), dirs.path().join("state"));
    for dir in [&data, &state] {
        std::fs::create_dir_all(dir).expect("a folder");
    }
    let server = AppServer::start(&data, &state);
    server.opened();
    (dirs, server)
}

/// The new server holds nothing of the first one: a store that changed on disk while no server ran
/// is what it answers with.
#[test]
#[serial(process_env)]
fn a_new_server_answers_with_what_is_on_disk_when_it_starts() {
    let _turn = serial();
    let (_dirs, server) = a_server();
    let api = format!("http://127.0.0.1:{}/api/projects", server.port);
    let (status, answer) = post_json(&api, &json!({ "name": "Before the restart" }));
    assert!((200..300).contains(&status), "{status}: {answer}");
    server.restart_with(|stores| {
        let file = stores.join("projects.json");
        let text = std::fs::read_to_string(&file).expect("the projects are on disk");
        let changed = text.replace("Before the restart", "Changed on disk");
        assert_ne!(changed, text, "the file holds the project's name: {text}");
        std::fs::write(&file, changed).expect("the file is written");
    });
    let projects = get_json(&api).to_string();
    assert!(projects.contains("Changed on disk"), "{projects}");
    assert!(!projects.contains("Before the restart"), "{projects}");
}

/// The first server's usage meter goes with it, so a call on it that no recorded answer gave is
/// reported at the restart: after it nothing could tell.
#[test]
#[should_panic(expected = "a model was called before the restart (1 calls, 0 recorded answers)")]
fn a_metered_call_no_recorded_answer_gave_is_reported_at_the_restart() {
    let stack = Stack::open_app(Seed::Base);
    stack.app_server().meter().record(
        "a-model",
        &LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: String::new(),
            model: "a-model".to_string(),
            backend: "api".to_string(),
            cost_usd: None,
            input_tokens: Some(1),
            output_tokens: Some(1),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        },
    );
    stack.restart_app();
}

/// The new server's usage meter starts at zero, so the recorded answers of the first one are not
/// expected on it.
#[test]
fn recorded_answers_before_a_restart_are_not_expected_on_the_new_servers_meter() {
    let stack = Stack::open_app(Seed::Base);
    stack
        .app_server()
        .finder
        .turns
        .fetch_add(3, Ordering::SeqCst);
    assert_eq!(stack.app_server().recorded(), 3);
    stack.restart_app();
    assert_eq!(stack.app_server().recorded(), 0);
    stack.assert_no_model_calls();
}

/// A model call that went around the recorded judgments before the restart is still reported
/// after it.
#[test]
#[serial(process_env)]
fn a_model_call_made_before_a_restart_is_still_reported_after_it() {
    let _turn = serial();
    let (_dirs, server) = a_server();
    let llm = Llm::for_backend(Backend::Api, Some(made_up_secret(&["sk", "ant", "test"])));
    tokio::runtime::Runtime::new()
        .expect("a runtime")
        .block_on(llm.complete(LlmRequest::new("hello").with_model("claude-sonnet-5-5")))
        .expect_err("no model answers on the dead address");
    let port = server.port;
    server.restart();
    assert_eq!(server.port, port, "the server is back at its address");
    let (after_open, _) = server.provider_connections();
    assert_eq!(after_open.len(), 1, "{after_open:?}");
    assert!(
        after_open[0].contains("POST /v1/messages"),
        "{after_open:?}"
    );
}
