#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1159, clicked through on the whole-app harness (#757): a deterministic only inspection of a
//! client engagement with no key ends complete, and its package exports.
//!
//! The seed is the base project made a client engagement on the API backend, with no key saved
//! (the other lanes save a made-up one). The test starts an inspection as a person does: browses
//! to the seeded repository, proposes rules, names the client, picks **Deterministic checks
//! only**, sets a spend limit of 1 and presses **Start inspection**. It waits for the run to end,
//! opens **Review** and presses **Export product**.
//!
//! Before the fix the run recorded the missing key as a blocked AI review nobody asked for, ended
//! incomplete and the export panel said "This inspection did not run to completion, so a client
//! package cannot be built". The test fails first on that refusal. It also reads that no model
//! was called and that the saved inspection names no failed part.
//!
//! Its own test binary, so the story adds its file here and never edits `clickthrough.rs`. Run it
//! with `scripts/clickthrough.sh`, or on its own:
//! `cargo test -p camerata-ui --features liveview-review --test clickthrough_det_only_no_key`.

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

use serde_json::json;

use support::{get_json, Screen, Seed, SeededProject, Stack};

/// The Inspection tab, where the seeded project lands.
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The client the inspection is for, typed into the Client name field.
const CLIENT: &str = "Sample Client";

/// The refusal the export panel gave before the fix.
const REFUSAL: &str = "This inspection did not run to completion";

/// The sample the inspection reads: the seeded repository's clone, with its files replaced by two
/// small clean ones, so the run leaves no held row for the release gate to ask a decision on and
/// the export can be refused for nothing but an incomplete run.
fn make_the_sample_clean(clone: &Path) {
    for entry in std::fs::read_dir(clone).expect("the clone's folder") {
        let path = entry.expect("an entry").path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            std::fs::remove_dir_all(&path).expect("a folder removed");
        } else {
            std::fs::remove_file(&path).expect("a file removed");
        }
    }
    std::fs::create_dir_all(clone.join("src")).expect("a folder");
    std::fs::write(clone.join("README.md"), "# A sample\n").expect("a file");
    std::fs::write(
        clone.join("src/lib.rs"),
        "pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n",
    )
    .expect("a file");
    for args in [
        vec!["add", "-A"],
        vec![
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            "a clean sample",
        ],
    ] {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .args(&args)
            .current_dir(clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The seeded project as the smoke walk had it: a client engagement on the API backend, with no
/// key saved anywhere, over a clean sample. The recorded judgments are never reached, because
/// nothing asks a model.
fn a_client_engagement_with_no_key(project: &SeededProject) {
    let id = project.project;
    make_the_sample_clean(project.clone);
    project.post(
        &format!("/api/projects/{id}/backend"),
        &json!({ "backend": "api" }),
    );
    project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": true }),
    );
}

/// Set a select to `value` the way a person's choice reaches the page.
fn choose(stack: &Stack, selector: &str, value: &str) {
    stack.wait_for(
        &format!("{selector} to be on the page"),
        &format!("!!document.querySelector({})", support::js_str(selector)),
    );
    stack.js(&format!(
        "(() => {{ const s = document.querySelector({}); s.value = {}; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()",
        support::js_str(selector),
        support::js_str(value)
    ));
}

#[test]
#[serial_test::serial(process_env)]
fn a_deterministic_only_inspection_with_no_key_ends_complete_and_its_package_exports() {
    let stack = Stack::open_app(Seed::variant("base").then(a_client_engagement_with_no_key));
    stack.open_project("Acme Portal", &INSPECTION);

    // Start an inspection as a person does.
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.type_into("#inspection-client-name", "", CLIENT);
    stack.key("Tab");
    choose(&stack, "#inspection-checks", "deterministic");
    stack.wait_for(
        "the estimate to say no model is called",
        "T.has('.audit-cost', 'Estimated cost')",
    );
    stack.type_into("#inspection-spend-limit", "", "1");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
    let before_start = stack.mark();
    stack.click("#preflight-start", "Start inspection");

    // The run ends on its results and Review opens on what it found.
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.settle(before_start, &["/review/tree"]);

    // It was a deterministic only run, so nothing asked a model anything.
    stack.assert_no_model_calls();
    let started: Vec<_> = stack
        .requests_since(before_start)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/onboard/audit/start")
        .collect();
    assert_eq!(started.len(), 1, "one inspection was started by the click");

    // The saved inspection ended complete: no failed part, nothing the export gate counts.
    let latest = get_json(&format!("{}/review", stack.api))["run_id"]
        .as_str()
        .expect("the latest inspection's id")
        .to_string();
    let record = stack.store("inspections");
    let saved = record["entries"]
        .as_array()
        .and_then(|all| all.iter().find(|i| i["id"] == json!(latest)))
        .unwrap_or_else(|| panic!("the latest inspection {latest} is not saved: {record}"));
    let text = saved.to_string();
    assert!(
        !text.contains("AI review (all passes)"),
        "a deterministic only run carries no AI review part: {text}"
    );
    assert!(
        !text.contains("auth_or_billing"),
        "nothing failed on billing or auth: {text}"
    );

    // Export product: the panel does not refuse, the package is saved and it is a zip.
    stack.wait_for(
        "the export button to be there",
        "T.has('.export-clear .btn-run', 'Export product')",
    );
    assert!(
        !stack.page_text().contains(REFUSAL),
        "the export panel refuses a complete run: {}",
        stack.page_text()
    );
    let calls_before = stack.platform_calls().len();
    // The records hold every toast since the page loaded: only those after the click count.
    let errors_before = stack.error_toasts().len();
    let path = stack.data.path().join("package-1159.zip");
    stack.script_platform(&json!({ "saves": [path] }));
    stack.click(".export-clear .btn-run", "Export product");
    // A refusal shows as an error toast and no save dialog is asked: wait for the save dialog or
    // an error toast, and say what it read, not a timeout. Only error toasts count (#1230): every
    // refusal on the export path is one, while the boot warning (no GitHub integration) or an info
    // toast from an earlier step ("Client name saved.") can still be up, and the success toast
    // ("Product export saved.") shows once the save is done. The toasts are read from the page's
    // record, never from the screen, where a toast that came and went would be missed (#775).
    stack.wait_on_state(
        "the export to ask for the save dialog or to refuse with an error toast",
        || {
            stack.platform_calls().len() > calls_before
                || stack.error_toasts().len() > errors_before
        },
        || {
            format!(
                "the calls: {:?}, the toasts: {:?}",
                stack.platform_calls(),
                stack.toasts()
            )
        },
    );
    assert!(
        stack.platform_calls().len() > calls_before,
        "the export asked for no save dialog and said: {}",
        stack.error_toasts()[errors_before..].join(" | ")
    );
    let save = stack.wait_for_platform_call(
        "the save dialog to have been asked",
        calls_before,
        "save_file",
    );
    assert_eq!(save["outcome"], "Saved", "{save}");
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("the app saved nothing at {}: {e}", path.display()));
    assert!(
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).is_ok(),
        "the saved package is a zip"
    );
    assert!(
        !stack.page_text().contains(REFUSAL),
        "the export refused after the click: {}",
        stack.page_text()
    );
}
