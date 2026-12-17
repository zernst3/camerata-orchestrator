//! `camerata-check` reads the browser AI call rule the way the full scan does on a Vite app
//! (#945). The rule decides where a package runs from its `package.json` and its HTML entry
//! (#786), which are not JavaScript: the binary's file walk now reads them through the rule's
//! `extra_interest_paths`, so a model call in the app's `src/` is the scan's Defect, not a
//! Not assessed row. Made-up repo (`acme-kiosk`); the key is a fake.

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use camerata_checks::arch_check_runner::collect_interest_files;
use camerata_checks::arch_checker::{all_checkers, RepoView, ViolationGrade};

const RULE: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";

/// The binary, pointed at this repo's rule corpus and a temp state folder (as in
/// `cli_integration.rs`).
fn bin() -> Command {
    let mut cmd = Command::cargo_bin("camerata-check").expect("camerata-check binary must build");
    cmd.env(
        "CAMERATA_CORPUS_PATH",
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../rules/principles"),
    )
    .env(
        "CAMERATA_STATE_DIR",
        std::env::temp_dir()
            .join("camerata-check-tests")
            .join("state"),
    )
    // A temp app data folder too (#985).
    .env(
        "CAMERATA_DATA_DIR",
        std::env::temp_dir()
            .join("camerata-check-tests")
            .join("data"),
    );
    cmd
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("a file has a folder")).expect("mkdir");
    std::fs::write(path, body).expect("write");
}

/// A Vite app: a build tool in `devDependencies`, its `index.html` and no server framework, so
/// every file under its `src/` runs in the browser. The call sits in `src/lib/`, whose path alone
/// says nothing about where it runs.
fn vite_app() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    write(
        root,
        "package.json",
        r#"{"name":"acme-kiosk","private":true,"devDependencies":{"vite":"5.0.0"}}"#,
    );
    write(
        root,
        "index.html",
        "<!doctype html><div id=\"root\"></div><script type=\"module\" src=\"/src/main.ts\"></script>\n",
    );
    write(
        root,
        "src/main.ts",
        "import { ask } from \"./lib/ask\";\nask(\"k\");\n",
    );
    write(
        root,
        "src/lib/ask.ts",
        "export const ask = (k: string) =>\n  fetch(\"https://api.openai.com/v1/chat/completions\", { headers: { Authorization: k } });\n",
    );
    dir
}

/// What the full scan reports: the rule's checker over every file of the repository, as the
/// scan's architectural tier hands them.
fn scan_rows(root: &Path) -> Vec<(ViolationGrade, String, usize)> {
    let files = collect_interest_files(root, &["**/*"]);
    let view = RepoView {
        spec: "acme/acme-kiosk",
        files: &files,
    };
    all_checkers()
        .into_iter()
        .filter(|c| c.rule_ids().contains(&RULE))
        .flat_map(|c| c.check(&view))
        .filter(|v| v.rule_id == RULE)
        .map(|v| (v.grade, v.file, v.line))
        .collect()
}

fn run_json(root: &Path) -> (Option<i32>, serde_json::Value, String) {
    let output = bin()
        .arg(root)
        .arg("--format")
        .arg("json")
        .arg("--rule-id")
        .arg(RULE)
        .output()
        .expect("must run");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    (output.status.code(), value, stdout)
}

#[test]
fn camerata_check_on_a_vite_app_gives_the_scans_defect() {
    let dir = vite_app();
    assert_eq!(
        scan_rows(dir.path()),
        [(ViolationGrade::Defect, "src/lib/ask.ts".to_string(), 2)],
        "the full scan reads the Vite app's src/ as browser code"
    );
    let (code, value, stdout) = run_json(dir.path());
    let violations = value["violations"].as_array().expect("violations");
    assert_eq!(violations.len(), 1, "{stdout}");
    assert_eq!(violations[0]["rule_id"], RULE, "{stdout}");
    assert_eq!(violations[0]["file"], "src/lib/ask.ts", "{stdout}");
    assert_eq!(violations[0]["line"], 2, "{stdout}");
    assert_eq!(violations[0]["needs_review"], false, "{stdout}");
    assert_eq!(
        value["not_assessed"].as_array().map(Vec::len),
        Some(0),
        "{stdout}"
    );
    assert_eq!(code, Some(1), "a Defect fails the build: {stdout}");
}

/// The twin: without the HTML entry the package is not a single-page app, so the scan and the
/// binary both say Not assessed, and the build is not failed on a guess.
#[test]
fn without_the_html_entry_camerata_check_and_the_scan_both_say_not_assessed() {
    let dir = vite_app();
    std::fs::remove_file(dir.path().join("index.html")).expect("remove");
    assert_eq!(
        scan_rows(dir.path()),
        [(ViolationGrade::NotAssessed, "src/lib/ask.ts".to_string(), 2)]
    );
    let (code, value, stdout) = run_json(dir.path());
    assert_eq!(
        value["violations"].as_array().map(Vec::len),
        Some(0),
        "{stdout}"
    );
    let not_assessed = value["not_assessed"].as_array().expect("not_assessed");
    assert_eq!(not_assessed.len(), 1, "{stdout}");
    assert_eq!(not_assessed[0]["file"], "src/lib/ask.ts", "{stdout}");
    assert_eq!(code, Some(0), "{stdout}");
}
