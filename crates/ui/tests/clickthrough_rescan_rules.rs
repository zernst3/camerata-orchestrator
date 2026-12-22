#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #1635, clicked through on the whole-app harness (#757): a rule is corrected after an inspection
//! and the code is not touched. **Rescan changes** in the Repository Workspace names the rule
//! instead of answering "Nothing changed", and **Run a full inspection** opens the Inspection tab.
//! The same path runs by keyboard. A record of the rules that cannot be read is said, a double
//! press asks once and an answer that lands after the person left the card changes nothing.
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

/// The answer once one rule of the seeded inspection was corrected.
const ONE_RULE: &str = "The code hasn't changed since the last inspection, but 1 rule has. Run a \
                        full inspection to use it.";

/// Press Tab until the control marked `control` has the focus, as a person with no mouse does.
fn tab_to(stack: &Stack, control: &str) {
    let has_focus = format!(
        "!!document.activeElement && document.activeElement.getAttribute('data-control') === '{control}'"
    );
    for _ in 0..300 {
        if stack.js_bool(&has_focus) {
            return;
        }
        stack.key("Tab");
    }
    panic!("300 Tab presses never reached {control}");
}

/// The paths of the requests other than reads since `mark`.
fn posts_since(stack: &Stack, mark: usize) -> Vec<String> {
    stack
        .requests_since(mark)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect()
}

#[test]
#[serial_test::serial(process_env)]
fn the_same_path_works_with_the_keyboard_alone() {
    let root = tempfile::tempdir().unwrap();
    let library = corrected_library(root.path());
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);
    stack.wait_text(".ws-repo-source", "(the inspected commit)");
    let inspections = stack.store("inspections");
    let _library = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &library);

    let before = stack.mark();
    tab_to(&stack, "rescan-changes");
    stack.key("Enter");
    stack.wait_text("#rescan-rules-answer", ONE_RULE);
    tab_to(&stack, "run-full-inspection");
    stack.key("Enter");
    stack.wait_for_screen(&INSPECTION);

    let posts = posts_since(&stack, before);
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(posts[0].ends_with("/rescan-changes"), "{posts:?}");
    assert_eq!(stack.store("inspections"), inspections);
    stack.assert_no_model_calls();
}

/// The record of the rules the inspection ran with is damaged on disk: the card says they cannot
/// be compared and why, never "Nothing changed", and the saved inspection stays as it is.
#[test]
#[serial_test::serial(process_env)]
fn a_damaged_record_of_the_rules_is_said_on_the_card() {
    let mut damaged = 0;
    let stack = Stack::open_app_with(Seed::Base, |data_dir| {
        let kept = data_dir.join("camerata/inspections/rule-snapshots");
        for entry in std::fs::read_dir(&kept).expect("the kept rules") {
            std::fs::write(entry.unwrap().path(), "not a rule record").unwrap();
            damaged += 1;
        }
    });
    assert!(damaged > 0, "the seeded inspection kept its rules");
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);
    stack.wait_text(".ws-repo-source", "(the inspected commit)");
    let inspections = stack.store("inspections");

    stack.click(RESCAN, "Rescan changes");
    stack.wait_text(
        "#rescan-rules-answer",
        "the rules it ran with can't be compared with today's: the saved copy can't be read.",
    );
    assert!(stack.js_bool("T.count('#rescan-rules-answer .rescan-rules-list') === 0"));
    assert!(!stack.page_text().contains("Nothing changed"));
    assert_eq!(stack.store("inspections"), inspections);
    stack.assert_no_model_calls();
}

/// Two presses in one go while the server is slow: one request. The person then leaves the card,
/// so its answer has nowhere to show: nothing opens or moves, and the card asks again as new.
#[test]
#[serial_test::serial(process_env)]
fn a_double_press_asks_once_and_a_late_answer_changes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let library = corrected_library(root.path());
    let stack = Stack::open_app_holding(
        Seed::Base,
        "/rescan-changes",
        std::time::Duration::from_secs(3),
    );
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);
    stack.wait_text(".ws-repo-source", "(the inspected commit)");
    let inspections = stack.store("inspections");
    let _library = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &library);

    let before = stack.mark();
    stack.js(&format!(
        "(() => {{ const b = document.querySelector('{RESCAN}'); b.click(); b.click(); }})()"
    ));
    stack.wait_text(RESCAN, "Starting");
    stack.open_screen(&INSPECTION);
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(posts_since(&stack, before).len(), 1);
    assert!(stack.js_bool("T.count('#rescan-rules-answer') === 0"));
    assert!(stack.text(INSPECTION.shows.0).contains(INSPECTION.shows.1));
    assert_eq!(stack.store("inspections"), inspections);

    stack.open_screen(&WORKSPACE);
    stack.click(RESCAN, "Rescan changes");
    stack.wait_text("#rescan-rules-answer", ONE_RULE);
    assert_eq!(stack.store("inspections"), inspections);
    stack.assert_no_model_calls();
}
