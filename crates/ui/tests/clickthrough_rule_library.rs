#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #816, clicked through on the whole-app harness (#757): a rule library with one rule file that
//! does not parse stops **Start inspection** before anything runs.
//!
//! The server in this process reads the library from `CAMERATA_CORPUS_PATH`, so this lane has its
//! own test binary and points it, for the whole process, at a copy of the bundled library with one
//! rule file broken. The test starts an inspection the way a person does, reads the refusal in
//! the Start inspection error band, clicks **Show**, lands on the Rules screen at that file, and
//! checks that no run was saved and no model was asked. Run it with `scripts/clickthrough.sh`.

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

use std::path::{Path, PathBuf};

use serde_json::json;

use support::{get_json, Screen, Seed, Stack};

/// The Inspection tab, where the seeded project lands (`full_app.rs` holds the same screen).
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

const REFUSAL: &str = "Not started: the rule library could not be fully loaded.";

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A copy of the bundled library under `root` with one rule file that does not parse (a string
/// left open, as a rename or a bad edit leaves it); returns the library and that file.
fn library_with_a_broken_file(root: &Path) -> (PathBuf, PathBuf) {
    let corpus = root.join("principles");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../rules/principles"),
        &corpus,
    );
    let broken = corpus.join("universal/arch-dead-code-1.toml");
    let mut text = std::fs::read_to_string(&broken).unwrap();
    text.push_str("title = \"unterminated\n");
    std::fs::write(&broken, text).unwrap();
    (corpus, broken)
}

#[test]
#[serial_test::serial(process_env)]
fn a_broken_rule_file_stops_start_inspection_and_show_opens_the_rules_screen_at_it() {
    let root = tempfile::tempdir().unwrap();
    let (corpus, broken) = library_with_a_broken_file(root.path());
    // The file as the bundled library has it: what fixing the file puts back.
    let good_text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../rules/principles/universal/arch-dead-code-1.toml"),
    )
    .unwrap();
    let broken = broken.display().to_string();

    // The seed command and the other programs the stack spawns read the bundled library and must
    // start on it: the broken copy is set only once the stack is up.
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    // For the rest of the process (this binary holds this one test): the server in this process
    // reads it at every start. The env lock covers Rust readers; a C-level reader would not be
    // covered, and there is none.
    let _library = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &corpus);

    // Ask for an inspection as a person does: browse to the seeded repository, propose rules and
    // inspect. The pre-flight opens.
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );

    // The pre-flight says why nothing can start, with the same sentence the server refuses with,
    // and Show.
    stack.wait_text(
        "#preflight-rule-library-refusal .preflight-refusal-text",
        REFUSAL,
    );
    let said = stack.text("#preflight-rule-library-refusal .preflight-refusal-text");
    assert!(
        said.contains(&format!("{broken}: it is not valid TOML")),
        "{said}"
    );
    assert!(said.ends_with("Fix it and start again."), "{said}");
    assert_eq!(
        stack.js_string("document.querySelector('.preflight-failed') ? 'failed' : 'none'"),
        "none",
        "the refusal is not worded as a failed pre-flight"
    );

    // Start is disabled and says why on hover and on focus: its title and its description are
    // the refusal sentence. Pressing it sends nothing.
    stack.wait_for(
        "Start to be disabled",
        "!!document.querySelector('#preflight-start[aria-disabled=\"true\"]')",
    );
    // It looks switched off: the same computed look as a real `disabled` run button, and the
    // not-allowed cursor.
    assert_eq!(
        stack.js_string(
            "(() => { const look = (e) => { const s = getComputedStyle(e); \
             return [s.cursor, s.backgroundColor, s.backgroundImage, s.color].join('|'); }; \
             const off = document.createElement('button'); off.className = 'btn-run'; \
             off.disabled = true; document.body.appendChild(off); \
             const want = look(off); off.remove(); \
             const got = look(document.querySelector('#preflight-start')); \
             return got === want && got.startsWith('not-allowed|') ? 'same' : got + ' vs ' + want; })()"
        ),
        "same",
        "the switched-off Start looks like a disabled run button"
    );
    assert_eq!(
        stack.js_string("document.querySelector('#preflight-start').title"),
        said,
        "the hover text is the refusal"
    );
    assert_eq!(
        stack.js_string(
            "document.getElementById(document.querySelector('#preflight-start')\
             .getAttribute('aria-describedby')).innerText.trim()"
        ),
        said,
        "the focus description is the refusal"
    );
    let before_start = stack.mark();
    stack.click("#preflight-start", "Start inspection");
    assert!(
        stack
            .requests_since(before_start)
            .into_iter()
            .all(|r| !(r.method == "POST" && r.path() == "/api/onboard/audit/start")),
        "a disabled Start sends nothing"
    );

    // Show, in the pre-flight: the Rules screen, at that file.
    stack.click("#preflight-rule-library-refusal-show-rule-file", "Show");
    stack.wait_text("#rules-file-problem .rules-file-path", &broken);
    assert_eq!(stack.text(".cockpit-nav-tab.on").trim(), "Rules");
    let why = stack.text("#rules-file-problem .rules-file-why");
    assert!(why.starts_with("it is not valid TOML"), "{why}");

    // Fix the file, go back and ask again: the pre-flight lets Start on and the Rules screen's
    // band for the old problem is gone.
    std::fs::write(&broken, &good_text).unwrap();
    stack.click(".cockpit-nav-tab", "Inspection");
    stack.wait_text(".onboard-title", "Inspection");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([aria-disabled]):not([disabled])')",
    );
    stack.click(".cockpit-nav-tab", "Rules");
    stack.wait_text(".h1", "Rules");
    assert!(
        !stack.js_bool("!!document.querySelector('#rules-file-problem')"),
        "the band for the fixed file is gone"
    );

    // Nothing ran: the runs list is empty and no model was asked.
    let listed = get_json(&format!("{}/api/inspections", stack.server));
    assert_eq!(
        listed["inspections"].as_array().map(Vec::len),
        Some(0),
        "no run is saved: {listed}"
    );
    stack.assert_no_model_calls();
}
