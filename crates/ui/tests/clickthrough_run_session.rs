#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1513, clicked through on the whole-app harness (#757): an inspection goes on, and keeps
//! reporting, while the operator is on another tab.
//!
//! The runs use the recorded judgments, so no model is called. A run is held at the harness's
//! finder gate for as long as a test needs it running. Run it with `scripts/clickthrough.sh`.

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

use std::path::Path;

use serde_json::Value;

use support::{get_json, js_str, InspectionPlace, Screen, Seed, Stack, INSPECTION};

const RULES: Screen = Screen {
    tab: "Rules",
    shows: (".h1", "Rules"),
    boot_reads: &["/rule-drift", "/repo-health"],
};

const SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".h1", "Settings"),
    boot_reads: &["/api/credentials", "/process-rule-config", "/ruleset"],
};

const LIMIT: &str = "#inspection-spend-limit";
const PROGRESS: &str = ".job-progress-label";
const JOB: &str = "/api/onboard/audit/job";

/// The parts done and in all that `selector` shows, as "12/40"; empty when it shows none.
fn parts_js(selector: &str) -> String {
    format!(
        "((((document.querySelector({}) || {{}}).textContent || '')\
           .match(/(\\d+) ?(?:of|\\/) ?(\\d+)/)) || []).slice(1).join('/')",
        js_str(selector)
    )
}

fn wait_for_progress(stack: &Stack) {
    stack.wait_for(
        "the progress of the running inspection",
        &format!("{} !== ''", parts_js(PROGRESS)),
    );
}

fn wait_for_results(stack: &Stack) {
    stack.wait_for(
        "the results of the run",
        "[...document.querySelectorAll('.audit-cost-label')].some(e => \
         e.textContent.trim() === 'Actual cost')",
    );
}

/// How many times the page asked the server to start a run, and asked how a run is doing.
fn asked_since(stack: &Stack, mark: usize) -> (usize, usize) {
    let seen = stack.requests_since(mark);
    let count = |method: &str, polled: bool| {
        seen.iter()
            .filter(|r| r.method == method)
            .filter(|r| {
                let rest = r.path().strip_prefix(JOB);
                rest.is_some_and(|id| id.starts_with('/') == polled)
            })
            .count()
    };
    (count("POST", false), count("GET", true))
}

/// The job the page polled last, as the server has it now.
fn job_now(stack: &Stack) -> Value {
    let polled = stack
        .requests()
        .iter()
        .rev()
        .map(|r| r.path().to_string())
        .find(|p| p.starts_with(&format!("{JOB}/")))
        .expect("the page polled a job");
    get_json(&format!("{}{polled}", stack.server))["job"].clone()
}

fn wait_for_the_job_to_end(stack: &Stack) {
    for _ in 0..600 {
        if job_now(stack)["status"] != "running" {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("the run never ended: {}", job_now(stack));
}

/// The run the saved draft holds: what a restart of the app reopens.
fn saved_run(stack: &Stack) -> Option<String> {
    let draft = get_json(&format!("{}/api/onboard/draft", stack.server));
    draft["audit"]["run_id"].as_str().map(str::to_string)
}

/// By mouse: Start pressed twice starts one run. It is polled behind two other tabs, its progress
/// and its choices are there on the way back, and it ends behind a tab with its results shown and
/// saved.
#[test]
#[serial_test::serial(process_env)]
fn a_run_goes_on_behind_other_tabs_and_its_results_are_there_and_saved() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.type_into(LIMIT, "", "25");
    stack.press_inspect();
    stack.wait_for_start_on();
    let held = stack.app_server().finder_gate.hold();
    let start = stack.mark();
    stack.press_start_twice();
    wait_for_progress(&stack);

    for screen in [&SETTINGS, &RULES] {
        stack.open_screen(screen);
        let away = stack.mark();
        for _ in 0..300 {
            if asked_since(&stack, away).1 >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(
            asked_since(&stack, away).1 >= 2,
            "the run is still followed behind {}",
            screen.tab
        );
    }
    stack.open_inspection(InspectionPlace::Main);
    wait_for_progress(&stack);
    assert_eq!(
        stack.js_string(&format!("document.querySelector({}).value", js_str(LIMIT))),
        "25",
        "the choices of the run are as they were made"
    );

    stack.open_screen(&SETTINGS);
    drop(held);
    wait_for_the_job_to_end(&stack);
    stack.open_inspection(InspectionPlace::Main);
    wait_for_results(&stack);
    let job = job_now(&stack);
    assert_eq!(job["status"], "done", "{job}");
    assert_eq!(asked_since(&stack, start).0, 1, "two presses start one run");
    let run = job["report"]["run_id"].as_str().map(str::to_string);
    assert!(run.is_some());
    for _ in 0..100 {
        if saved_run(&stack) == run {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(
        saved_run(&stack),
        run,
        "the results shown are the ones saved"
    );
    stack.assert_no_model_calls();
}

/// The same path without a mouse: Start, another tab and back with Tab and Enter alone.
#[test]
#[serial_test::serial(process_env)]
fn a_run_started_and_left_by_keyboard_is_there_on_the_way_back() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();
    stack.wait_for_start_on();
    let held = stack.app_server().finder_gate.hold();
    stack.tab_to_and_enter(support::PREFLIGHT_START, "Start inspection");
    wait_for_progress(&stack);
    stack.tab_to_and_enter(".cockpit-nav-tab", "Settings");
    stack.wait_for_screen(&SETTINGS);
    stack.tab_to_and_enter(".cockpit-nav-tab", "Inspection");
    stack.wait_for_screen(&INSPECTION);
    wait_for_progress(&stack);
    drop(held);
    wait_for_results(&stack);
}

/// The failing path: a start the server refuses says why, still says it after a visit to another
/// tab, and starting again once it is fixed clears it.
#[test]
#[serial_test::serial(process_env)]
fn a_refused_start_still_says_why_after_another_tab_and_a_new_start_clears_it() {
    const BANNER: &str = ".scan-job-failed-banner";
    let empty = tempfile::tempdir().unwrap();
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();
    stack.wait_for_start_on();
    // The rule library goes away between the pre-flight and Start.
    let missing: &Path = &empty.path().join("principles");
    let library = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", missing);
    stack.press_start();
    stack.wait_text(
        BANNER,
        "Not started: the rule library could not be fully loaded.",
    );
    let said = stack.text(BANNER);

    stack.open_screen(&SETTINGS);
    stack.open_inspection(InspectionPlace::Main);
    stack.wait_text(BANNER, "Not started");
    assert_eq!(stack.text(BANNER), said, "the same reason, word for word");

    drop(library);
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.start_and_finish();
    assert!(
        !stack.js_bool(&format!("!!document.querySelector({})", js_str(BANNER))),
        "a run that went through leaves no refusal"
    );
}

/// The app's page is closed and opened again while the inspection runs. The run is the server's,
/// so it ends, and the page opened again has its results.
#[test]
#[serial_test::serial(process_env)]
fn a_page_opened_again_in_the_middle_of_a_run_gets_its_results() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();
    stack.wait_for_start_on();
    let held = stack.app_server().finder_gate.hold();
    stack.press_start();
    wait_for_progress(&stack);
    stack.reload();
    drop(held);
    wait_for_the_job_to_end(&stack);
    let run = job_now(&stack)["report"]["run_id"]
        .as_str()
        .map(str::to_string);
    assert!(run.is_some());
    stack.reload();
    stack.open_project("Acme Portal", &INSPECTION);
    wait_for_results(&stack);
    assert_eq!(saved_run(&stack), run);
}
