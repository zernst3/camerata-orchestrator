//! The pre-start check names files it will not read (#855, #861): smart contract code, each image,
//! font or other binary type and a file type nothing recognizes each show as a row of their own,
//! a row expands to its file paths when clicked, and Start stays on. The seed is the base project
//! ready for an inspection, with a made up `.sol` contract, two `.png` images, `font.woff2` and a `.zzz`
//! file committed to its clone.

use std::process::Command;

use super::full_app::INSPECTION;
use super::support::{ready_to_inspect, Seed, SeededProject, Stack};

// A story's seed is an associated constant on `Seed`, declared in the story's own file.
#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, ready to inspect, whose clone also holds `contracts/Token.sol`,
    /// `logo.png`, `icon.png`, `font.woff2` and `notes.zzz`.
    pub const WithNotReadFiles: Seed = Seed::variant("base").then(add_not_read_files);
}

/// The seed's setup: the inspection set up as a person does, then the five files committed to the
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
    std::fs::write(dir.join("logo.png"), b"\x89PNG\r\n\x1a\n").expect("a made-up image");
    std::fs::write(dir.join("icon.png"), b"\x89PNG\r\n\x1a\n").expect("a second made-up image");
    std::fs::write(dir.join("font.woff2"), b"wOF2").expect("a made-up font");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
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
        "a contract, two images, a font and a file of an unknown type",
    ]);
}

#[test]
fn the_pre_start_check_lists_smart_contract_binary_and_unknown_types_and_rows_expand_to_paths() {
    let stack = Stack::open_app(Seed::WithNotReadFiles);
    stack.open_project("Acme Portal", &INSPECTION);

    // Add the seeded repository as a person does and propose rules: the pre-start check runs.
    stack.propose_rules();

    // The rows sit in a container that starts closed (#1583 layout): open it first.
    stack.wait_text(".not-read-groups .long-block-head", "Files not read");
    // The number beside the name counts the files, not the rows: two images share one row.
    assert_eq!(stack.text(".not-read-groups .long-block-count").trim(), "5");
    let shown = "document.querySelector('.not-read-rows-body').getClientRects().length > 0";
    assert!(!stack.js_bool(shown), "the list starts closed");
    stack.click(".not-read-groups .long-block-head", "Files not read");
    stack.wait_for("the list to open", shown);
    // The keyboard closes and opens it too, in a narrow and a wide window.
    for width in [700, 1600] {
        stack.set_window(width, 900);
        stack.js("document.querySelector('.not-read-groups .long-block-head').focus()");
        stack.key("Enter");
        stack.wait_for("the list to close", &format!("!({shown})"));
        stack.key(" ");
        stack.wait_for("the list to open again", shown);
    }

    // Every group shows as rows, collapsed: no path is listed yet. The image and the font are
    // under their own group (#861), never under File type not recognized.
    stack.wait_text(
        ".not-read-row-toggle",
        "Smart contract code (outside this inspection): 1 file",
    );
    stack.wait_text(
        ".not-read-row-toggle",
        "Images, fonts and other binary files (not code) (.png, 2 files)",
    );
    stack.wait_text(
        ".not-read-row-toggle",
        "Images, fonts and other binary files (not code) (.woff2, 1 file)",
    );
    stack.wait_text(
        ".not-read-row-toggle",
        "File type not recognized (.zzz, 1 file)",
    );
    assert_eq!(
        stack.js_string("String(T.count('.not-read-row-toggle'))"),
        "4"
    );
    assert!(
        !stack.js_bool("T.has('.not-read-row-toggle', 'File type not recognized (.png')"),
        "the image is under File type not recognized:\n{}",
        stack.page_text()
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
    stack.click(".not-read-row-toggle", "(not code) (.woff2");
    stack.wait_text(".not-read-path", "font.woff2");

    // Information only: Start stays on.
    assert!(
        stack.inspect_is_on(),
        "the pre-start check held Start:\n{}",
        stack.page_text()
    );
    stack.assert_no_model_calls();
}
