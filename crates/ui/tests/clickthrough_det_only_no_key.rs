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

/// What the failure message says about the run when Review never shows: how many inspections the
/// server saved (a run that ended saves one; a stuck run saves none) and the `status` of every
/// row the server lists (`live`, `interrupted` and so on). The page text alone cannot say whether
/// the run is still going, failed or never started. The liveview log is already printed in full
/// by the wait, and the whole-app server runs in this process, so it writes no log file.
fn run_report(saved: &serde_json::Value, listing: &serde_json::Value) -> String {
    let mut out = String::new();
    match saved["entries"].as_array() {
        Some(entries) => {
            let ids: Vec<&str> = entries.iter().filter_map(|e| e["id"].as_str()).collect();
            let noun = if entries.len() == 1 {
                "inspection"
            } else {
                "inspections"
            };
            out.push_str(&format!(
                "\n--- the server's saved inspections ---\n{} {noun} saved{}\n",
                entries.len(),
                if ids.is_empty() {
                    String::new()
                } else {
                    format!(": {}", ids.join(", "))
                }
            ));
            // Each one's own dates, status and error: the seed's inspection and the run's differ
            // here.
            for e in entries {
                let mut line = format!("{}:", e["id"].as_str().unwrap_or("?"));
                for (label, key) in [
                    ("kind", "kind"),
                    ("started", "started_at"),
                    ("finished", "finished_at"),
                    ("status", "status"),
                    ("error", "error"),
                ] {
                    if let Some(v) = e[key].as_str() {
                        line.push_str(&format!(" {label} {v};"));
                    }
                }
                out.push_str(&line);
                out.push('\n');
            }
        }
        None => out.push_str(
            "\n--- the server's saved inspections ---\nthe saved inspections could not be read\n",
        ),
    }
    out.push_str(&listing_line("GET /api/inspections", listing));
    out
}

/// The server's run listing `listing` (as `label` asked for it): each row as `id (status)`.
fn listing_line(label: &str, listing: &serde_json::Value) -> String {
    let mut out = format!("--- the server's run listing ({label}) ---\n");
    match listing["inspections"].as_array() {
        Some(rows) if rows.is_empty() => out.push_str("no runs listed\n"),
        Some(rows) => {
            let runs: Vec<String> = rows
                .iter()
                .map(|r| {
                    format!(
                        "{} ({})",
                        r["id"].as_str().unwrap_or("?"),
                        r["status"].as_str().unwrap_or("no status")
                    )
                })
                .collect();
            out.push_str(&format!("{}\n", runs.join(", ")));
        }
        None => out.push_str("the listing could not be read\n"),
    }
    out
}

/// The requests the page made since Start, one line each, repeats once.
fn request_report(requests: &[String]) -> String {
    let mut out = String::from("--- requests since Start inspection ---\n");
    if requests.is_empty() {
        out.push_str("no requests since Start\n");
        return out;
    }
    let mut seen: Vec<&str> = Vec::new();
    for r in requests {
        if !seen.contains(&r.as_str()) {
            seen.push(r);
            out.push_str(r);
            out.push('\n');
        }
    }
    out
}

/// The ids of the audit jobs the page polled in `requests` (`GET /api/onboard/audit/job/<id>`),
/// each once, at most three.
fn job_ids(requests: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for r in requests {
        let Some(rest) = r.strip_prefix("GET /api/onboard/audit/job/") else {
            continue;
        };
        let id = rest.split(['/', '?']).next().unwrap_or_default();
        if !id.is_empty() && !ids.iter().any(|i| i == id) && ids.len() < 3 {
            ids.push(id.to_string());
        }
    }
    ids
}

/// What the server says of each polled job: its status and message.
fn job_report(jobs: &[(String, serde_json::Value)]) -> String {
    let mut out = String::from("--- the server's view of each polled job ---\n");
    if jobs.is_empty() {
        out.push_str("no job was polled\n");
    }
    for (id, body) in jobs {
        if body["job"].is_null() {
            out.push_str(&format!("{id}: the server has no such job\n"));
            continue;
        }
        out.push_str(&format!(
            "{id} ({}): {}\n",
            body["job"]["status"].as_str().unwrap_or("no status"),
            body["job"]["message"].as_str().unwrap_or("no message")
        ));
    }
    out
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

    // The run ends on its results and Review opens on what it found. If it never does, the
    // failure says what the server did, not only the settings screen the page was left on.
    stack.wait_for_reporting(
        "the run to end and Review to show",
        "T.has('#review-open', 'Review')",
        |s| {
            let null = serde_json::Value::Null;
            let mut report = run_report(
                &s.try_store("inspections").unwrap_or(null.clone()),
                &support::try_get_json(&format!("{}/api/inspections", s.server))
                    .unwrap_or(null.clone()),
            );
            // The same listing for the run's own project, in case the open project differs.
            report.push_str(&listing_line(
                &format!("GET /api/inspections?project_id={}", s.project),
                &support::try_get_json(&format!(
                    "{}/api/inspections?project_id={}",
                    s.server, s.project
                ))
                .unwrap_or(null.clone()),
            ));
            // What the page asked of the server since Start, and what the server says of the jobs
            // it polled: a run that never started differs from one that started and failed.
            let requests: Vec<String> = s
                .requests_since(before_start)
                .iter()
                .map(|r| format!("{} {}", r.method, r.path()))
                .collect();
            report.push_str(&request_report(&requests));
            let jobs: Vec<(String, serde_json::Value)> = job_ids(&requests)
                .into_iter()
                .map(|id| {
                    let body =
                        support::try_get_json(&format!("{}/api/onboard/audit/job/{id}", s.server))
                            .unwrap_or(null.clone());
                    (id, body)
                })
                .collect();
            report.push_str(&job_report(&jobs));
            report
        },
    );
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
    let path = stack.data.path().join("package-1159.zip");
    stack.script_platform(&json!({ "saves": [path] }));
    stack.click(".export-clear .btn-run", "Export product");
    // A refusal shows as an error toast and no save dialog is asked: wait for the save dialog or
    // an error toast, and say what it read, not a timeout. Any error toast in the run fails the
    // test, however early it was raised (#1230); the boot warning (no GitHub integration) and info
    // toasts ("Client name saved.") are not error toasts, and the success toast ("Product export
    // saved.") shows once the save is done. The error toasts are read from the page's record from
    // its start, never from the screen, where a toast that came and went would be missed (#775).
    stack.wait_on_state(
        "the export to ask for the save dialog or to refuse with an error toast",
        || stack.platform_calls().len() > calls_before || !stack.error_toasts().is_empty(),
        || {
            format!(
                "the calls: {:?}, the error toasts: {:?}, the toasts: {:?}",
                stack.platform_calls(),
                stack.error_toasts(),
                stack.toasts()
            )
        },
    );
    let errors = stack.error_toasts();
    assert!(errors.is_empty(), "the export said: {}", errors.join(" | "));
    assert!(
        stack.platform_calls().len() > calls_before,
        "the export asked for no save dialog and raised no error toast"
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

/// The failure's diagnostic: when Review never shows, the failure names what the server did, not
/// only the settings screen the page was left on.
#[test]
fn the_timeout_report_names_the_saved_inspections_and_each_runs_status() {
    let none = run_report(&json!({ "entries": [] }), &json!({ "inspections": [] }));
    assert!(none.contains("0 inspections saved"), "{none}");
    assert!(none.contains("no runs listed"), "{none}");

    let one = run_report(
        &json!({ "entries": [{ "id": "insp-1" }] }),
        &json!({ "inspections": [
            { "id": "insp-1", "status": "complete" },
            { "id": "insp-2", "status": "live" }
        ] }),
    );
    assert!(one.contains("1 inspection saved"), "{one}");
    assert!(one.contains("insp-1"), "{one}");
    assert!(one.contains("insp-1 (complete)"), "{one}");
    assert!(one.contains("insp-2 (live)"), "{one}");

    let unreadable = run_report(&json!(null), &json!(null));
    assert!(
        unreadable.contains("saved inspections could not be read"),
        "{unreadable}"
    );
    assert!(
        unreadable.contains("listing could not be read"),
        "{unreadable}"
    );
}

/// The saved inspection a failing run shows may be the seed's, not the run's: the report dates it
/// and prints its own status and error, so the two can be told apart.
#[test]
fn the_report_dates_each_saved_inspection_and_prints_its_own_status_and_error() {
    let r = run_report(
        &json!({ "entries": [{
            "id": "insp-1", "kind": "scan",
            "started_at": "2026-11-02T10:00:00Z", "finished_at": "2026-11-02T10:05:00Z",
            "status": "failed", "error": "no build id"
        }] }),
        &json!({ "inspections": [] }),
    );
    assert!(r.contains("started 2026-11-02T10:00:00Z"), "{r}");
    assert!(r.contains("finished 2026-11-02T10:05:00Z"), "{r}");
    assert!(r.contains("status failed"), "{r}");
    assert!(r.contains("error no build id"), "{r}");
}

/// What the page asked of the server since Start, and what the server says of each job the page
/// polled, tell a run that never started from one that started and failed.
#[test]
fn the_report_lists_the_requests_since_start_and_reads_each_jobs_status() {
    let requests: Vec<String> = [
        "POST /api/onboard/audit/start",
        "GET /api/onboard/audit/job/job-7",
        "GET /api/onboard/audit/job/job-7",
        "POST /api/onboard/audit/job/job-7/cancel",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let listed = request_report(&requests);
    assert!(listed.contains("POST /api/onboard/audit/start"), "{listed}");
    assert_eq!(
        listed.matches("GET /api/onboard/audit/job/job-7").count(),
        1,
        "{listed}"
    );
    assert_eq!(job_ids(&requests), vec!["job-7".to_string()]);

    let jobs = job_report(&[(
        "job-7".to_string(),
        json!({ "job": { "status": "failed", "message": "does not know which build it is" } }),
    )]);
    assert!(jobs.contains("job-7 (failed)"), "{jobs}");
    assert!(jobs.contains("does not know which build it is"), "{jobs}");

    let gone = job_report(&[("job-8".to_string(), json!(null))]);
    assert!(gone.contains("job-8: the server has no such job"), "{gone}");

    let none = request_report(&[]);
    assert!(none.contains("no requests since Start"), "{none}");
}
