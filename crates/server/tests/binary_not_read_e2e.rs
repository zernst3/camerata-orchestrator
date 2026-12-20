#![allow(clippy::unwrap_used)]
//! END-TO-END (#861): images, fonts and other binary files are named as their own Not read group,
//! "Images, fonts and other binary files (not code)", in `camerata count` (text and JSON), the
//! pre-start check (the command line warning and the preflight wire the app reads) and Coverage,
//! so "File type not recognized" is left for types nobody has listed. Each type is still one line
//! with its count, and every path is still listed. Every repo is a made-up fixture in a temp
//! folder.

use std::path::Path;

use camerata_server::ai_audit::ScanMode;
use camerata_server::onboard::count::count_repo;
use camerata_server::onboard::scope::ScanScope;
use camerata_server::onboard::{self, SelectedRule};

const RULE: &str = "ARCH-DEAD-CODE-1";
const SPEC: &str = "acme/app";
const BINARY: &str = "Images, fonts and other binary files (not code)";
const UNRECOGNIZED: &str = "File type not recognized";

fn write(root: &Path, rel: &str, content: &[u8]) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn git(dest: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(dest)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A committed TypeScript repo with `logo.png`, `font.woff2` and `a.zzz`, or (the control)
/// without them.
fn fixture(with_unread: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "package.json",
        br#"{"private":true,"dependencies":{"react":"^18"}}"#,
    );
    write(
        root,
        "src/app.tsx",
        b"import './wired';\nexport const A = () => null;\n",
    );
    write(root, "src/wired.ts", b"export const wired = 1;\n");
    if with_unread {
        write(root, "logo.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
        write(root, "font.woff2", b"wOF2\0\x01\0\0");
        write(root, "a.zzz", b"made-up notes\n");
    }
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "binary-e2e@example.test"]);
    git(root, &["config", "user.name", "Binary E2E"]);
    git(root, &["add", "-f", "."]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

fn group_paths<'a>(count: &'a onboard::count::RepoCount, reason: &str) -> Vec<&'a str> {
    count
        .not_read
        .iter()
        .find(|g| g.reason == reason)
        .unwrap_or_else(|| panic!("no not-read group {reason:?}: {:?}", count.not_read))
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect()
}

#[test]
fn count_names_the_image_and_font_under_their_own_group_in_text_and_json() {
    let dir = fixture(true);
    let control = fixture(false);
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    let plain = count_repo(control.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    assert_eq!(
        (count.total_files, count.total_lines),
        (plain.total_files, plain.total_lines),
        "none of the three is counted"
    );
    assert_eq!(group_paths(&count, BINARY), ["font.woff2", "logo.png"]);
    assert_eq!(group_paths(&count, UNRECOGNIZED), ["a.zzz"]);

    let text = count.to_text();
    assert!(
        text.contains(&format!(
            "not read, {BINARY} (2 files, by type: 1 .png, 1 .woff2): font.woff2; logo.png\n"
        )),
        "{text}"
    );
    assert!(
        text.contains("not read, File type not recognized (1 file, by type: 1 .zzz): a.zzz\n"),
        "{text}"
    );

    let json = serde_json::to_value(&count).unwrap();
    let groups = json["not_read"].as_array().unwrap();
    let reasons: Vec<&str> = groups
        .iter()
        .map(|g| g["reason"].as_str().unwrap())
        .collect();
    assert_eq!(reasons, [BINARY, UNRECOGNIZED], "{json}");
    assert_eq!(groups[0]["files"][0]["path"], "font.woff2");
    assert_eq!(groups[0]["files"][1]["path"], "logo.png");
    assert_eq!(groups[1]["files"][0]["path"], "a.zzz");
}

#[tokio::test]
async fn the_pre_start_check_names_each_binary_type_under_the_new_group() {
    let dir = fixture(true);
    let sources = vec![(SPEC.to_string(), dir.path().to_path_buf())];

    // The command line's warning.
    let (refusal, warnings) =
        camerata_server::onboard::scope::start_checks(&sources, &ScanScope::none()).await;
    assert_eq!(refusal, None, "no group holds a start");
    for line in [
        format!(
            "{BINARY} (.png, 1 file). Not read for the inspection, billed or searched for \
             secrets: app/logo.png."
        ),
        format!(
            "{BINARY} (.woff2, 1 file). Not read for the inspection, billed or searched for \
             secrets: app/font.woff2."
        ),
        "File type not recognized (.zzz, 1 file). Not read for the inspection, billed or \
         searched for secrets: app/a.zzz."
            .to_string(),
    ] {
        assert!(warnings.contains(&line), "missing {line:?} in {warnings:?}");
    }

    // The preflight wire the app's pre-start check is drawn from: binary types first, then the
    // types nobody has listed.
    let facts =
        camerata_server::preflight::gather_scan_facts(&sources, &[], None, &ScanScope::none())
            .await;
    let rows = camerata_server::preflight::repo_sizes(&[SPEC.to_string()], &facts, &[], None);
    let row = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(
        row["unrecognized_types"],
        serde_json::json!([
            {"line": format!("{BINARY} (.png, 1 file)"), "paths": ["app/logo.png"]},
            {"line": format!("{BINARY} (.woff2, 1 file)"), "paths": ["app/font.woff2"]},
            {"line": "File type not recognized (.zzz, 1 file)", "paths": ["app/a.zzz"]},
        ]),
        "{row}"
    );
    assert_eq!(row["files"], serde_json::json!(3), "{row}");
}

async fn run(root: &Path) -> onboard::ScanReport {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
    let selected = vec![SelectedRule {
        id: RULE.to_string(),
        directive: "binary e2e".to_string(),
        repos: Vec::new(),
    }];
    let (report, _manifest) = onboard::audit_repos_controlled(
        &camerata_server::credentials::MemoryCredentialStore::new(),
        &[(SPEC.to_string(), root.to_path_buf())],
        &selected,
        Vec::new(),
        None,
        None,
        ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        false, // run_ai_review: zero API spend
        true,  // run_deterministic: the floor and the architectural engine
        None,
        camerata_server::llm::BackendResolution::Api,
        Some(&corpus),
        &std::collections::HashMap::new(),
        camerata_server::cost_cap::RunControls::default(),
    )
    .await;
    report
}

#[tokio::test]
async fn coverage_names_the_binary_group_and_leaves_not_recognized_for_the_rest() {
    let dir = fixture(true);
    let report = run(dir.path()).await;
    let gaps = camerata_server::report_export::coverage_gaps::coverage_gaps(&report);
    let rows: Vec<(&str, &str)> = gaps
        .skipped_files
        .iter()
        .map(|r| (r.path.as_str(), r.reason.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("a.zzz", UNRECOGNIZED),
            ("font.woff2", BINARY),
            ("logo.png", BINARY)
        ],
        "{:?}",
        gaps.skipped_files
    );
    let types: Vec<&str> = gaps
        .unrecognized_types
        .iter()
        .map(|n| n.text.as_str())
        .collect();
    assert_eq!(
        types,
        [
            format!("{BINARY} (.png, 1 file)").as_str(),
            format!("{BINARY} (.woff2, 1 file)").as_str(),
            "File type not recognized (.zzz, 1 file)",
        ]
    );
    let summary = gaps.skipped_summary.clone().unwrap();
    assert!(
        summary.starts_with(
            "3 files were not read for the inspection: 2 of images, fonts and other binary files \
             (not code), 1 of a file type not recognized. 3 files were not searched for secrets: \
             2 of images, fonts and other binary files (not code), 1 of a file type not \
             recognized."
        ),
        "{summary}"
    );
}
