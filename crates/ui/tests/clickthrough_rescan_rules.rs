#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1635, clicked through on the whole-app harness (#757): a rule is corrected after an inspection
//! and the code is not touched. **Rescan changes** in the Repository Workspace names the rule
//! instead of answering "Nothing changed", and **Run a full inspection** opens the Inspection tab.
//!
//! The server in this process reads the library from `CAMERATA_CORPUS_PATH`, so this lane has its
//! own test binary and points it at a copy of the bundled library with one rule's title corrected.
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

use support::{Screen, Seed, Stack};

/// The Inspection tab, where the seeded project lands (`full_app.rs` holds the same screen).
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The Repository Workspace, with a card for each repository of the project.
const WORKSPACE: Screen = Screen {
    tab: "Repository Workspace",
    shows: (".h1", "Repository Workspace"),
    boot_reads: &["/checkout", "/git/log"],
};

const RESCAN: &str = "[data-control=\"rescan-changes\"]";

/// A rule the seeded inspection has findings under, and its file in the library.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const RULE_FILE: &str = "universal/sec-no-raw-sql-concat-1.toml";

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

/// A copy of the bundled library under `root` with [`RULE`]'s title corrected.
fn corrected_library(root: &Path) -> PathBuf {
    let library = root.join("principles");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../rules/principles"),
        &library,
    );
    let file = library.join(RULE_FILE);
    let text = std::fs::read_to_string(&file).unwrap();
    let corrected = text.replacen("\ntitle = \"", "\ntitle = \"Corrected: ", 1);
    assert_ne!(text, corrected, "the rule file was edited");
    std::fs::write(&file, corrected).unwrap();
    library
}

#[test]
#[serial_test::serial(process_env)]
fn a_corrected_rule_is_named_by_rescan_changes_and_a_full_inspection_is_offered() {
    let root = tempfile::tempdir().unwrap();
    let library = corrected_library(root.path());
    // The seed writes the inspection with the bundled library's rules; the correction comes after.
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);

    // The code is at the inspected commit and nothing was corrected yet.
    stack.wait_text(".ws-repo-source", "(the inspected commit)");
    stack.click(RESCAN, "Rescan changes");
    stack.wait_text(".toast-msg", "Nothing changed since the inspected commit.");
    let inspections = stack.store("inspections");

    let _library = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &library);
    let before = stack.mark();
    stack.click(RESCAN, "Rescan changes");
    stack.wait_text(
        "#rescan-rules-answer",
        "The code hasn't changed since the last inspection, but 1 rule has. Run a full \
         inspection to use it.",
    );
    let listed = stack.text("#rescan-rules-answer .rescan-rules-list");
    assert!(listed.starts_with(&format!("{RULE}: ")), "{listed}");
    assert!(
        listed.contains(" finding)") || listed.contains(" findings)"),
        "{listed}"
    );

    // The offer opens the Inspection tab. It starts nothing, and the saved inspection is as it was.
    stack.click(
        "[data-control=\"run-full-inspection\"]",
        "Run a full inspection",
    );
    stack.wait_for_screen(&INSPECTION);
    let posts: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(posts[0].ends_with("/rescan-changes"), "{posts:?}");
    assert_eq!(stack.store("inspections"), inspections);
    stack.assert_no_model_calls();
}
