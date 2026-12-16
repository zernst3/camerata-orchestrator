//! A test that starts git starts it quiet (#1208). Git may run work in the background after a
//! command returns (since git 2.47 a commit's automatic maintenance runs detached and takes
//! `.git/objects/maintenance.lock` for a moment), and a test that copies or reads `.git` right
//! after can then see a file vanish: `a_repository_link_moved_to_another_folder_is_refused`
//! failed at random in CI with `NotFound` for that reason. Every `git` a test starts passes the
//! shared settings (`camerata_server::test_git::DETERMINISTIC_GIT`: no auto `gc`, no maintenance,
//! no fsmonitor) right after `Command::new("git")`.
//!
//! This scan holds the line: a `Command::new("git")` in test code whose next lines do not name
//! `DETERMINISTIC_GIT` fails the build. Three kinds are let through, by design:
//! - a version probe (`--version`), which makes no repository;
//! - product code (before a file's `mod tests {`), which is not a fixture;
//! - the files in [`EXEMPT`], each with its reason.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

/// Files whose git calls are not fixtures, with the reason.
const EXEMPT: [(&str, &str); 1] = [(
    "crates/server/tests/git_env_isolation.rs",
    "tests how the product isolates git from the caller's GIT_* variables; its one git call is a plain read",
)];

/// The spawn the scan looks for, written in two pieces so that this file's own sample code is not
/// read as a spawn by the offline lint of `camerata/tests/no_test_downloads.rs`.
const SPAWN: &str = concat!("Command::", "new(\"git\")");

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if name == "target" || name == "templates" || name.starts_with('.') {
                continue;
            }
            rust_files(&path, out);
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// A file that is test code from its first line: under `tests/` or `test_support/`, or named
/// `*_test.rs`, `*_tests.rs`, `test.rs` or `tests.rs`.
fn is_test_file(relative: &str) -> bool {
    let name = relative.rsplit('/').next().unwrap_or_default();
    relative.contains("/tests/")
        || relative.contains("/test_support/")
        || name.ends_with("_test.rs")
        || name.ends_with("_tests.rs")
        || name == "test.rs"
        || name == "tests.rs"
}

/// Lines (1-based) of `Command::new("git")` in test code that are not followed by the settings.
fn loud_git_calls(relative: &str, text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let from = if is_test_file(relative) {
        0
    } else {
        match lines.iter().position(|l| l.starts_with("mod tests {")) {
            Some(start) => start,
            None => return Vec::new(),
        }
    };
    let mut loud = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(from) {
        if !line.contains(SPAWN) {
            continue;
        }
        let window = lines[i..lines.len().min(i + 3)].join("\n");
        if window.contains("DETERMINISTIC_GIT") || window.contains("\"--version\"") {
            continue;
        }
        loud.push(i + 1);
    }
    loud
}

#[test]
fn every_git_a_test_starts_passes_the_deterministic_settings() {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("tools"), &mut files);
    files.sort();
    let mut loud = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // This file names the pattern as data.
        if relative.ends_with("test-env/tests/quiet_git_fixtures.rs")
            || EXEMPT.iter().any(|(path, _)| *path == relative)
        {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        for line in loud_git_calls(&relative, &text) {
            loud.push(format!("{relative}:{line}"));
        }
    }
    assert!(
        loud.is_empty(),
        "a test starts git without the deterministic settings (add \
         `.args(camerata_server::test_git::DETERMINISTIC_GIT)` right after the git spawn, \
         inside the server crate `crate::test_git::DETERMINISTIC_GIT`):\n{}",
        loud.join("\n")
    );
}

#[test]
fn the_scan_sees_a_loud_call_and_lets_the_quiet_ones_through() {
    let loud = format!(
        "mod tests {{\n    fn a() {{\n        {SPAWN}\n            .arg(\"init\");\n    }}\n}}\n"
    );
    assert_eq!(loud_git_calls("crates/x/src/lib.rs", &loud), vec![3]);
    let quiet = format!("mod tests {{\n    fn a() {{\n        {SPAWN}\n            .args(crate::test_git::DETERMINISTIC_GIT)\n            .arg(\"init\");\n    }}\n}}\n");
    assert!(loud_git_calls("crates/x/src/lib.rs", &quiet).is_empty());
    let probe = format!("fn a() {{\n    {SPAWN}\n        .arg(\"--version\");\n}}\n");
    assert!(loud_git_calls("crates/x/tests/a.rs", &probe).is_empty());
    // Product code, before the test module, is not a fixture.
    let product = format!("fn run() {{\n    {SPAWN}.arg(\"fetch\");\n}}\nmod tests {{\n}}\n");
    assert!(loud_git_calls("crates/x/src/lib.rs", &product).is_empty());
    // A test file is test code from its first line.
    assert_eq!(loud_git_calls("crates/x/src/a_tests.rs", &product), vec![2]);
}
