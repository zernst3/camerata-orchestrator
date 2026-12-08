//! The pre-start check names files it will not read (#855): smart contract code and a file type
//! nothing recognizes each show as a row of their own, a row expands to its file paths when
//! clicked, and Start stays on. The seed is the base project ready for an inspection, with a made
//! up `.sol` contract and a `.zzz` file committed to its clone.

use std::process::Command;

use serde_json::json;

use super::full_app::INSPECTION;
use super::support::{ready_to_inspect, Seed, SeededProject, Stack};

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, ready to inspect, whose clone also holds `contracts/Token.sol` and
    /// `notes.zzz`.
    pub const WithNotReadFiles: Seed = Seed::variant("base").then(add_not_read_files);
}

/// The seed's setup: the inspection set up as a person does, then the two files committed to the
/// seed's clone (the walk reads what git tracks).
fn add_not_read_files(project: &SeededProject) {
    ready_to_inspect(project);
    let dir = project.clone;
    std::fs::create_dir_all(dir.join("contracts")).expect("a contracts folder");
    std::fs::write(
        dir.join("contracts/Token.sol"),
        "pragma solidity ^0.8.0;\ncontract Token {}\n",
    )
    .expect("a made-up contract");
    std::fs::write(dir.join("notes.zzz"), "made-up notes\n").expect("a made-up file");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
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
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-q",
        "-m",
        "a contract and a file of an unknown type",
    ]);
}

#[test]
fn the_pre_start_check_lists_smart_contract_and_unknown_types_and_rows_expand_to_paths() {
    let stack = Stack::open_app(Seed::WithNotReadFiles);
    stack.open_project("Acme Portal", &INSPECTION);

    // Add the seeded repository as a person does and propose rules: the pre-start check runs.
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");

    // Both groups show as rows, collapsed: no path is listed yet.
    stack.wait_text(
        ".not-read-row-toggle",
        "Smart contract code (outside this inspection): 1 file",
    );
    stack.wait_text(
        ".not-read-row-toggle",
        "File type not recognized (.zzz, 1 file)",
    );
    assert!(
        !stack.js_bool("T.has('.not-read-path', 'contracts/Token.sol')"),
        "a row is open before it is clicked:\n{}",
        stack.page_text()
    );

    // Each row opens to its file paths.
    stack.click(".not-read-row-toggle", "Smart contract code");
    stack.wait_text(".not-read-path", "contracts/Token.sol");
    stack.click(".not-read-row-toggle", "File type not recognized (.zzz");
    stack.wait_text(".not-read-path", "notes.zzz");

    // Information only: Start stays on.
    assert!(
        stack.js_bool("!!document.querySelector(\"[data-tour='run-inspection']:not([disabled])\")"),
        "the pre-start check held Start:\n{}",
        stack.page_text()
    );
    stack.assert_no_model_calls();
}
