//! #791 on the whole app (#757): the Repository Workspace card of a repository with a commit newer
//! than its inspection offers **Rescan changes** with **Also read files that import a changed
//! file** beside it, off. The test ticks the box, clicks **Rescan changes** and reads the started
//! rescan's header, which the server writes only for a request that asked for importers: "plus 0
//! files that import a changed file (0 lines)" (the seeded clone's files import nothing). Which
//! files a ticked rescan reads is the server's tests' job (`client_source/rescan_importers_tests.rs`);
//! the unticked request and a Fix verification's retest are clicked in the real components
//! (`cockpit/remediation/read_importers_click_tests.rs`). The server is the one in this process; no
//! model is called.

use std::process::Command;

use super::full_app::{INSPECTION, WORKSPACE};
use super::support::{self, Seed, SeededProject, Stack};

const BOX: &str = "[data-control=\"read-importers\"]";
const RESCAN: &str = "[data-control=\"rescan-changes\"]";

/// The seed: an inspection ready to be re-run in the app, then one commit after the inspected
/// one, so the card offers **Rescan changes**.
fn ready_and_moved(project: &SeededProject) {
    support::ready_to_inspect(project);
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .args(args)
            .current_dir(project.clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    std::fs::write(
        project.clone.join("RESCAN_NOTE.md"),
        "A change after the inspection.\n",
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-q",
        "-m",
        "a change after the inspection",
    ]);
}

fn ticked(stack: &Stack) -> bool {
    stack.js_bool(&format!(
        "document.querySelector({}).checked === true",
        support::js_str(BOX)
    ))
}

#[test]
#[serial_test::serial(process_env)]
fn ticking_the_box_asks_the_rescan_for_importers_and_its_header_says_so() {
    let stack = Stack::open_app(Seed::Base.then(ready_and_moved));
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);

    // The card offers the rescan with the box beside it, off.
    stack.wait_text(RESCAN, "Rescan changes");
    stack.wait_text(
        ".ws-source-actions",
        "Also read files that import a changed file",
    );
    assert!(!ticked(&stack), "off by default");

    // Ticking it sends nothing; the rescan then asks for importers.
    let before = stack.mark();
    stack.click(BOX, "");
    stack.wait_for(
        "the box ticked",
        &format!(
            "document.querySelector({}).checked === true",
            support::js_str(BOX)
        ),
    );
    assert!(
        stack
            .requests_since(before)
            .into_iter()
            .all(|r| r.method != "POST"),
        "ticking sends nothing"
    );
    stack.click(RESCAN, "Rescan changes");
    stack.wait_toast("plus 0 files that import a changed file (0 lines)");
    // Other toasts can be up at the same time (the GitHub notice on a fresh app), so read the
    // toast that carries the rescan's header, not the first one on the page: from the page's
    // record of its toasts, which does not depend on the toast still being on screen (#775).
    let header = stack
        .toasts()
        .into_iter()
        .find(|t| t.contains("files that import a changed file"))
        .unwrap_or_default();
    assert!(
        header.starts_with("Delta retest of changes since "),
        "{header}"
    );
    let posts: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(
        posts
            .iter()
            .filter(|p| p.ends_with("/rescan-changes"))
            .count(),
        1,
        "{posts:?}"
    );
    stack.assert_no_model_calls();
}
