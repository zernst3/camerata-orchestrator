#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #892: the resume refusal of #576, clicked through on the whole-app harness (#757).
//!
//! The seed is the base project ready for an inspection, with one saved cockpit inspection of it
//! that its spend limit stopped ([`Seed::RefusedResume`](support::Seed)). The run is written by
//! the server's own code (`camerata_server::test_support::resume_refusal`): its one stored reply
//! recorded no cost and its model has no list price, so the spend limit cannot count what the run
//! already spent, and a resume under it is refused before anything is sent.
//!
//! The test opens the project as a person does, reads the offer to finish the inspection, clicks
//! **Run what remains**, reads the refusal word for word and a switched-off Start that says why,
//! presses Start, and checks that nothing started: no resume or start was asked for, the run's
//! folder is as it was, no other run was saved and no model was asked. Then it follows the way out
//! the refusal names, starting the inspection again, up to the pre-flight, whose Start is on.
//!
//! Its own test binary, so this story adds its file here and never edits `clickthrough.rs`. Run it
//! with `scripts/clickthrough.sh`, which runs every click-through binary, or on its own:
//! `cargo test -p camerata-ui --features liveview-review --test clickthrough_resume_refusal`.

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
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::OnceLock;

use serde_json::json;

use camerata_server::test_support::resume_refusal::seed_unpriced_run;
use support::{get_json, js_str, ready_to_inspect, Screen, Seed, SeededProject, Stack};

/// The Inspection tab, where the seeded project lands and the saved inspection is offered
/// (`full_app.rs` holds the same screen).
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The seeded run's id, kept for the test's assertions.
static RUN: OnceLock<String> = OnceLock::new();

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project ready for an inspection, with a saved inspection of it that its spend
    /// limit stopped and whose resume is refused.
    pub const RefusedResume: Seed = Seed::variant("base").then(seed_a_refused_resume);
}

/// The seed's setup: the project made ready for an inspection through the server's own routes,
/// then the saved run, written by the run store's own code in this process, whose state folder is
/// the stack's.
fn seed_a_refused_resume(project: &SeededProject) {
    ready_to_inspect(project);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the seed");
    let id = runtime
        .block_on(seed_unpriced_run(
            project.project,
            "acme/portal",
            project.clone,
        ))
        .unwrap_or_else(|why| panic!("the refused resume's seed failed: {why}"));
    RUN.set(id).expect("one seed per process");
}

/// The bytes of every file under `dir`, by its path under `dir`.
fn files_under(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(at).expect("a readable folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let name = path.strip_prefix(root).expect("under the root");
                out.insert(
                    name.display().to_string(),
                    std::fs::read(&path).expect("a readable file"),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

#[test]
fn a_resume_its_spend_limit_cannot_count_is_refused_and_start_is_off_and_nothing_starts() {
    let stack = Stack::open_app(Seed::RefusedResume);
    let id = RUN.get().expect("the seed saved a run").clone();
    // The stack's state folder: the server in this process holds it in the environment while
    // the stack is open.
    let runs = camerata_server::run_store::runs_dir();
    assert!(
        runs.starts_with(stack.data.path()),
        "the runs folder is the stack's own: {}",
        runs.display()
    );
    let run_dir = runs.join(&id);
    let sentence = format!(
        "Run {id} cannot be resumed under its spend limit of $5.00: 1 stored reply recorded no \
         cost, and vendor/unpriced has no list price to price its tokens from, so the limit \
         cannot count what the run already spent. Nothing was sent to a model. Start the \
         inspection again to run it under a limit."
    );
    let line = format!("Cannot resume now: {sentence}");

    // The project opens on its Inspection tab, which offers to finish the saved inspection and
    // says what stopped it.
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_text(
        ".saved-inspection-offer .onboard-gate-h",
        "This inspection did not finish",
    );
    assert!(
        stack
            .text(".saved-inspection-offer .saved-inspection-reasons")
            .contains(
                "the spend limit stopped the run; 4 parts did not run and were never checked"
            ),
        "the offer names what stopped the run"
    );
    let offer = stack.text(".saved-inspection-offer .onboard-gate-b");
    assert!(
        offer.contains("the cost of finishing it is not known") && !offer.contains('$'),
        "the offer names the cost as not known, with no dollar figure: {offer}"
    );
    let folder_before = files_under(&run_dir);
    let runs_before = files_under(&runs).len();

    // Run what remains: the plan the server previews, and its refusal word for word.
    let before = stack.mark();
    stack.click(
        ".saved-inspection-offer .scan-run-what-remains",
        "Run what remains",
    );
    let said = format!("#scan-resume-refusal-{id}");
    stack.wait_text(&said, "Cannot resume now");
    let plan_read = format!("/api/inspections/{id}/plan");
    stack.settle(before, &[plan_read.as_str()]);
    assert_eq!(stack.text(&said).trim(), line, "the refusal, word for word");
    let plan = get_json(&format!("{}/api/inspections/{id}/plan", stack.server));
    assert_eq!(
        plan["refusal"],
        sentence.as_str(),
        "the server says the same"
    );
    assert_eq!(
        stack
            .text(".saved-inspection-offer .scan-resume-plan-text")
            .trim(),
        plan["text"].as_str().expect("the plan's text").trim(),
        "the plan shown is the server's"
    );

    // Start is there but switched off, and says why on hover and on focus: its title and its
    // description are the refusal line.
    let start = ".saved-inspection-offer .scan-resume-start-refused";
    stack.wait_for(
        "Start to be switched off",
        &format!(
            "!!document.querySelector({})",
            js_str(&format!("{start}[aria-disabled=\"true\"]"))
        ),
    );
    assert!(
        !stack.js_bool("!!document.querySelector('.scan-resume-confirm')"),
        "a refused plan has no live Start"
    );
    assert_eq!(
        stack.js_string(&format!(
            "document.querySelector({}).textContent.trim()",
            js_str(start)
        )),
        "Start: run only these parts"
    );
    assert_eq!(
        stack.js_string(&format!("document.querySelector({}).title", js_str(start))),
        line,
        "the hover text is the refusal"
    );
    assert_eq!(
        stack.js_string(&format!(
            "document.getElementById(document.querySelector({}).getAttribute('aria-describedby'))\
             .innerText.trim()",
            js_str(start)
        )),
        line,
        "the focus description is the refusal"
    );
    // It looks switched off: the same computed look as the same button disabled, and the
    // not-allowed cursor.
    assert_eq!(
        stack.js_string(&format!(
            "(() => {{ const look = (e) => {{ const s = getComputedStyle(e); \
             return [s.cursor, s.backgroundColor, s.color].join('|'); }}; \
             const shown = document.querySelector({}); \
             const off = document.createElement('button'); off.className = shown.className; \
             off.disabled = true; shown.parentNode.appendChild(off); \
             const want = look(off); off.remove(); const got = look(shown); \
             return got === want && got.startsWith('not-allowed|') ? 'same' : got + ' vs ' + want; }})()",
            js_str(start)
        )),
        "same",
        "the switched-off Start looks like a disabled button"
    );

    // Pressing it starts nothing: no resume, no start, no job; the run's folder is as it was, no
    // other run was saved, and no model was asked.
    let before_start = stack.mark();
    stack.click(start, "Start: run only these parts");
    stack.settle(before_start, &[]);
    let sent: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method != "GET")
        .map(|r| format!("{} {}", r.method, r.path()))
        .collect();
    assert!(
        sent.iter().all(|r| !r.ends_with("/resume")
            && !r.ends_with("/restart")
            && !r.starts_with("POST /api/onboard/audit")),
        "a refused resume sent nothing that starts a run: {sent:?}"
    );
    assert_eq!(
        stack.text(&said).trim(),
        line,
        "the refusal stays on screen"
    );
    assert!(
        files_under(&run_dir) == folder_before,
        "the run's folder changed: a resume started on it"
    );
    assert_eq!(
        files_under(&runs).len(),
        runs_before,
        "another run was saved"
    );
    let listed = get_json(&format!("{}/api/inspections", stack.server));
    let row = listed["inspections"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == id.as_str()))
        .unwrap_or_else(|| panic!("the run is listed: {listed}"))
        .clone();
    assert_eq!(row["status"], "incomplete", "the run is not live: {row}");
    let server = stack.app_server();
    assert_eq!(
        server.finder.turns.load(Ordering::SeqCst),
        0,
        "the finder was asked"
    );
    assert!(
        server
            .batches
            .accepted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty(),
        "a batch was sent"
    );
    stack.assert_no_model_calls();

    // The way out the refusal names: start the inspection again. The screen offers it below the
    // offer, and the pre-flight lets Start on. It is not pressed: this test starts nothing.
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
    stack.assert_no_model_calls();
}
