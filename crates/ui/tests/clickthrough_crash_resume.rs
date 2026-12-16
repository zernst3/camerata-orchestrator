#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1188 (Inspection ready A7): after a crash mid-inspection, or after a normal Stop, opening the
//! app again returns where you were, offers **Run what remains**, and running it finishes the
//! inspection with no finding lost or doubled.
//!
//! Each test drives the whole app on the harness of #757 the way the operator does: open the
//! project, browse to the repository, **Propose rules**, **Inspect code against selected rules**,
//! read the pre-flight and press **Start inspection**. The finder's pieces are held (the harness's
//! finder gate) so the run is still working when it is cut short:
//!
//! * the crash test kills the app process, which leaves the data and state folders in place
//!   (`Stack::crash`), and opens the app again over them;
//! * the Stop test presses **Stop inspection**, then closes and opens the app again.
//!
//! Then the test opens the project again (the saved draft asks to **Continue where you left
//! off**), reads that the screen shows the interrupted inspection with **Run what remains** on
//! it (the restored draft is open, which is where the offer may be hidden), runs it, and compares
//! the finding set of the finished inspection with an uninterrupted run of the same seed: the same
//! findings, none lost and none doubled.
//!
//! Its own test binary, so this story adds its file here and never edits `clickthrough.rs`. Run it
//! with `scripts/clickthrough.sh crash_resume`.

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

use std::collections::BTreeMap;

use serde_json::json;

use support::{get_json, Screen, Seed, Stack};

/// The Inspection tab, where the seeded project lands (`full_app.rs` holds the same screen).
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// How the first run is cut short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cut {
    /// The app process is killed with the run still working.
    Crash,
    /// The operator presses **Stop inspection**, then closes the app.
    Stop,
}

/// Browse to the seeded repository, propose rules, inspect and read the pre-flight, up to the
/// point where **Start inspection** is on. The same clicks as the live scan view's click-through.
fn up_to_start(stack: &Stack) {
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([aria-disabled]):not([disabled])')",
    );
}

/// The id of the newest job the page has followed, from the request log.
fn job_the_page_follows(stack: &Stack) -> Option<String> {
    stack.requests().iter().rev().find_map(|r| {
        r.path()
            .strip_prefix("/api/onboard/audit/job/")
            .filter(|id| !id.contains('/'))
            .map(str::to_string)
    })
}

/// The finding set of the inspection the app finished last: what the server's job holds as the
/// report, one line per finding, sorted. A finding lost is a line missing, a finding doubled is a
/// line twice, so the lines are kept as a list and never as a set.
fn findings_of_last_job(stack: &Stack) -> Vec<String> {
    let job = job_the_page_follows(stack).expect("the page followed a job");
    let state = get_json(&format!("{}/api/onboard/audit/job/{job}", stack.server))["job"].clone();
    assert_eq!(state["status"], "done", "the job ended: {state}");
    let mut lines: Vec<String> = state["report"]["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("the job holds a report with findings: {state}"))
        .iter()
        .map(|f| {
            ["repo", "path", "line", "rule_id", "severity", "snippet"]
                .iter()
                .map(|k| f[*k].to_string())
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect();
    lines.sort();
    lines
}

/// Wait for the finished inspection's results: first the server's job the page follows (a screen
/// that already shows an earlier run's cost would pass a wait on the label alone), then the actual
/// cost the run's own meter recorded.
fn wait_for_results(stack: &Stack) {
    let started = std::time::Instant::now();
    loop {
        let done = job_the_page_follows(stack).is_some_and(|job| {
            get_json(&format!("{}/api/onboard/audit/job/{job}", stack.server))["job"]["status"]
                == "done"
        });
        if done {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(180),
            "the inspection's job did not end"
        );
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    stack.wait_for(
        "the finished inspection's results",
        "[...document.querySelectorAll('.audit-cost-label')].some(e => \
         e.textContent.trim() === 'Actual cost')",
    );
}

/// An inspection of the seed, from the first click to its results, with nothing cut short.
fn uninterrupted_findings() -> Vec<String> {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    up_to_start(&stack);
    stack.click("#preflight-start", "Start inspection");
    wait_for_results(&stack);
    let findings = findings_of_last_job(&stack);
    assert!(
        !findings.is_empty(),
        "the seed's inspection finds something, or the comparison proves nothing"
    );
    findings
}

/// Cut the first run short as `cut` says, open the app again and finish the inspection from the
/// offer. Returns the finished inspection's findings and the app it ended in.
fn cut_short_then_finish(cut: Cut, propose_fails_once: bool) -> (Vec<String>, Stack) {
    let first = Stack::open_app(Seed::Inspect);
    first.open_project("Acme Portal", &INSPECTION);
    up_to_start(&first);
    // The hold opens the gate when dropped, so a failed wait never leaves the run stuck.
    let mut held = Some(first.app_server().finder_gate.hold());
    first.click("#preflight-start", "Start inspection");
    first.wait_for(
        "the running inspection",
        "!!document.querySelector('.det-tool') && !!document.querySelector('.det-progress-count')",
    );
    let crashed = match cut {
        Cut::Crash => first.crash(),
        Cut::Stop => {
            first.click(".audit-thinking .btn-stop", "Stop inspection");
            drop(held.take());
            first.wait_for(
                "the stopped inspection to offer what remains",
                "T.has('.scan-run-what-remains', 'Run what remains')",
            );
            first.crash()
        }
    };
    let stack = crashed.reopen();
    drop(held);

    // Back where you were: the Projects home, the project, its saved draft.
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    stack.wait_text(".rule-modal-head", "Onboarding in progress");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.wait_for_screen(&INSPECTION);
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");

    // The offer is on screen, with the restored draft open: visible, not only in the page.
    stack.wait_for(
        "the offer to Run what remains",
        "T.has('.scan-run-what-remains', 'Run what remains')",
    );
    assert!(
        stack.js_bool(
            "(() => { const b = [...document.querySelectorAll('.scan-run-what-remains')]\
             .find(e => e.textContent.includes('Run what remains')); \
             if (!b) return false; const r = b.getBoundingClientRect(); \
             return r.width > 0 && r.height > 0 && b.offsetParent !== null; })()"
        ),
        "Run what remains is on screen, not hidden"
    );
    // One offer, not two: the screen holds no result of its own, so no second button is drawn.
    assert!(
        stack.js_bool("T.count('.scan-run-what-remains') === 1"),
        "one Run what remains on screen"
    );
    stack.click(".scan-run-what-remains", "Run what remains");
    stack.wait_for(
        "the plan's Start",
        "!!document.querySelector('.scan-resume-confirm')",
    );
    if propose_fails_once {
        // The rules the results are drawn over are proposed again on the way back in, and that
        // request fails once: the operator must be told why and offered Retry (A4 on the resume
        // path), and Retry must bring the results.
        stack.app_server().fail_next_propose();
    }
    stack.click(".scan-resume-confirm", "");
    if propose_fails_once {
        stack.wait_text(
            ".propose-failure .propose-failure-text",
            "could not be reached",
        );
        assert_eq!(
            stack
                .js_string("document.querySelector('.propose-failure').getAttribute('data-cause')"),
            "network"
        );
        stack.click(".propose-failure .propose-retry", "Retry");
        stack.wait_for(
            "the notice to go once the rules are proposed",
            "T.count('.propose-failure') === 0",
        );
    }
    wait_for_results(&stack);

    let findings = findings_of_last_job(&stack);
    (findings, stack)
}

/// A finding set as lines with their count, for a failure that names what differs.
fn counted(lines: &[String]) -> BTreeMap<&str, usize> {
    let mut out = BTreeMap::new();
    for line in lines {
        *out.entry(line.as_str()).or_insert(0) += 1;
    }
    out
}

fn assert_same_findings(resumed: &[String], whole: &[String]) {
    let (a, b) = (counted(resumed), counted(whole));
    let lost: Vec<_> = b
        .iter()
        .filter(|(k, n)| a.get(*k).copied().unwrap_or(0) < **n)
        .collect();
    let doubled: Vec<_> = a
        .iter()
        .filter(|(k, n)| b.get(*k).copied().unwrap_or(0) < **n)
        .collect();
    assert!(
        lost.is_empty() && doubled.is_empty(),
        "the resumed inspection's findings differ from an uninterrupted run's:\n  lost: {lost:?}\n  \
         doubled or new: {doubled:?}"
    );
    assert_eq!(resumed, whole, "the same findings, in the same count");
}

#[test]
fn a_crash_mid_inspection_reopens_to_run_what_remains_and_finishes_with_every_finding() {
    let whole = uninterrupted_findings();
    let (resumed, stack) = cut_short_then_finish(Cut::Crash, false);
    assert_same_findings(&resumed, &whole);
    // One inspection of the project is saved for it, not one more.
    let listed = get_json(&format!("{}/api/inspections", stack.server));
    let rows = listed["inspections"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        rows.iter().all(|r| r["status"] != "interrupted"),
        "nothing is left to resume: {listed}"
    );
    stack.assert_no_model_calls();
}

#[test]
fn a_normal_stop_reopens_to_run_what_remains_and_finishes_with_every_finding() {
    let whole = uninterrupted_findings();
    let (resumed, stack) = cut_short_then_finish(Cut::Stop, false);
    assert_same_findings(&resumed, &whole);
    stack.assert_no_model_calls();
}

#[test]
fn a_failed_propose_rules_on_the_resume_path_says_why_and_retry_finishes_the_inspection() {
    let whole = uninterrupted_findings();
    let (resumed, stack) = cut_short_then_finish(Cut::Crash, true);
    assert_same_findings(&resumed, &whole);
    stack.assert_no_model_calls();
}
