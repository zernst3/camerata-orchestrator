#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1115, clicked through on the whole-app harness (#757): from a changed-install refusal (#709),
//! through the "Reinstall eslint" button, to a clean tools part on resume.
//!
//! An inspection is started by a click with the finder's pieces held (the harness's finder gate),
//! so the scan tools, which run after the model passes, have not started. The test then adds a
//! file to the eslint workspace the start installed (the seed is a TypeScript repository), in
//! the server's tooling folder (a temporary one), and lets the run go on. eslint is refused, so the run ends with a failed tools part and the
//! "Reinstall eslint" button under it. The click moves the changed folder aside under `changed/`
//! and installs eslint fresh; **Run what remains** then runs the tools part again, clean. No model
//! is called.
//!
//! Run it with `scripts/clickthrough.sh`.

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

use support::{Screen, Seed, Stack};

/// The Inspection tab, where the seeded project lands (`full_app.rs` holds the same screen).
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The eslint workspace the `eslint` link under `tooling` points to, once its install is
/// complete (its whole-tree record is written last).
fn installed_eslint(tooling: &Path) -> Option<PathBuf> {
    let link = tooling.join("eslint");
    if !link.join(".camerata-tree.sha256").exists() {
        return None;
    }
    link.canonicalize().ok()
}

/// Whether a file named `name` is anywhere under `root`.
fn holds(root: &Path, name: &str) -> Option<PathBuf> {
    let mut walk = vec![root.to_path_buf()];
    while let Some(dir) = walk.pop() {
        for entry in std::fs::read_dir(&dir).ok()?.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                walk.push(path);
            } else if path.file_name().is_some_and(|n| n == name) {
                return Some(path);
            }
        }
    }
    None
}

#[test]
#[serial_test::serial(process_env)]
fn a_changed_eslint_is_reinstalled_from_its_failed_part_and_the_resume_runs_it_clean() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    let tooling = stack.app_server().tooling().to_path_buf();

    // Start an inspection as a person does, with the finder's pieces held.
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
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
    let held = stack.app_server().finder_gate.hold();
    stack.click("#preflight-start", "Start inspection");

    // The start installed eslint (the seed is a TypeScript repository) and checked its tree.
    // Change the install before eslint runs.
    let started = std::time::Instant::now();
    let workspace = loop {
        if let Some(dir) = installed_eslint(&tooling) {
            break dir;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(120),
            "the start never installed eslint under {}",
            tooling.display()
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    std::fs::write(
        workspace.join("node_modules/eslint/bin/planted.js"),
        b"// planted\n",
    )
    .unwrap();
    drop(held);

    // The run ends with the tools part failed, and the button under it.
    stack.wait_for(
        "the failed tools part with its Reinstall eslint button",
        "[...document.querySelectorAll('.scan-incomplete-banner .reinstall-tool button')]\
         .some(b => b.textContent.trim() === 'Reinstall eslint')",
    );
    let banner = stack.text(".scan-incomplete-banner");
    assert!(
        banner.contains("eslint was not run because")
            && banner.contains("planted.js was added to its install after Camerata installed it."),
        "the failed part names eslint and the file: {banner}"
    );

    // Reinstall eslint: the changed folder is kept under changed/, whole, and eslint is fresh.
    stack.click(
        ".scan-incomplete-banner .reinstall-tool button",
        "Reinstall eslint",
    );
    stack.wait_text(
        ".scan-incomplete-banner .reinstall-tool-done",
        "eslint was installed again.",
    );
    let done = stack.text(".scan-incomplete-banner .reinstall-tool-done");
    let kept: Vec<String> = std::fs::read_dir(tooling.join("changed"))
        .expect("a changed/ folder")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].starts_with("eslint-"), "{kept:?}");
    assert_eq!(
        done.trim(),
        format!(
            "eslint was installed again. The changed copy is kept at changed/{}; you may delete it.",
            kept[0]
        )
    );
    let planted = holds(&tooling.join("changed").join(&kept[0]), "planted.js")
        .expect("the planted file is kept in the changed copy");
    assert_eq!(std::fs::read(planted).unwrap(), b"// planted\n");
    let fresh = installed_eslint(&tooling).expect("eslint is installed again");
    assert!(
        holds(&fresh, "planted.js").is_none(),
        "the fresh install is clean"
    );

    // Run what remains: the tools part runs again, and eslint's failed part is gone. The seed's
    // other parts that did not run (clippy with no Cargo.toml, semgrep off in the test
    // environment) stay as they were.
    const PARTS: &str = "JSON.stringify([...document.querySelectorAll('.scan-incomplete-banner .scan-failure summary')].map(e => e.textContent.trim()))";
    let parts =
        |stack: &Stack| -> Vec<String> { serde_json::from_str(&stack.js_string(PARTS)).unwrap() };
    let before: Vec<String> = parts(&stack);
    assert!(
        before
            .iter()
            .any(|p| p.contains("eslint was not run because")),
        "{before:?}"
    );
    // The group review waits on every failed part, so it names eslint's and runs on the resume
    // too.
    let expected: Vec<String> = before
        .iter()
        .filter(|p| !p.contains("eslint was not run because"))
        .filter(|p| !p.contains("1 part failed (acme/portal, the eslint preview pass)"))
        .cloned()
        .collect();
    assert_eq!(
        expected.len() + 2,
        before.len(),
        "the eslint part and the group review waiting on it: {before:#?}"
    );
    stack.click(".scan-run-what-remains", "Run what remains");
    stack.wait_for(
        "the resume's plan",
        "!!document.querySelector('.scan-resume-confirm:not([disabled])')",
    );
    let before_resume = stack.mark();
    stack.click(".scan-resume-confirm", "Start: run only these parts");
    let started = std::time::Instant::now();
    loop {
        let now = parts(&stack);
        let plan =
            stack.js_string("(document.querySelector('.scan-resume-plan') || {}).innerText || ''");
        if now == expected && plan.is_empty() {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(180),
            "the resume never ran eslint clean.\nbefore: {before:#?}\nnow: {now:#?}\nplan: {plan}"
        );
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let resumed: Vec<_> = stack
        .requests_since(before_resume)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path().ends_with("/resume"))
        .collect();
    assert_eq!(resumed.len(), 1, "one resume was started by the click");
    let notes = stack.js_string(
        "[...document.querySelectorAll('.scan-coverage-note')].map(e => e.textContent).join('|')",
    );
    assert!(
        !notes.contains("was not run because"),
        "no tool is refused after the reinstall: {notes}"
    );
    stack.assert_no_model_calls();
}
