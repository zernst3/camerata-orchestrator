#![allow(clippy::unwrap_used)]
//! END-TO-END (#996 item 1): compiled code and packaged builds (`.dll`, `.class`, `.wasm` and the
//! rest) are code, so they were kept out of the "(not code)" binary group. They are named as their
//! own Not read group, "Compiled code and packaged builds (not source code)", in `camerata count`
//! (text and JSON), the pre-start check (the command line warning and the preflight wire the app
//! reads) and Coverage, never under File type not recognized. Each type is still one line with its
//! count, and every path is still listed. Every repo is a made-up fixture in a temp folder.

use std::path::Path;

use camerata_server::ai_audit::ScanMode;
use camerata_server::onboard::count::count_repo;
use camerata_server::onboard::scope::ScanScope;
use camerata_server::onboard::{self, SelectedRule};

const RULE: &str = "ARCH-DEAD-CODE-1";
const SPEC: &str = "acme/app";
const BINARY: &str = "Images, fonts and other binary files (not code)";
const COMPILED: &str = "Compiled code and packaged builds (not source code)";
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

/// A committed TypeScript repo with `lib/App.dll`, `java/Main.class`, `logo.png` and `a.zzz`, or
/// (the control) without them.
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
        write(root, "lib/App.dll", b"MZ\x90\0\x03\0\0\0");
        write(root, "java/Main.class", b"\xca\xfe\xba\xbe\0\0\0\x34");
        write(root, "logo.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
        write(root, "a.zzz", b"made-up notes\n");
    }
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "compiled-e2e@example.test"]);
    git(root, &["config", "user.name", "Compiled E2E"]);
    git(root, &["add", "-f", "."]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

fn group_paths<'a>(count: &'a onboard::count::RepoCount, reason: &str) -> Vec<&'a str> {
    count
        .not_read
        .iter()
        .find(|g| g.reason == reason)
        .map(|g| g.files.iter().map(|f| f.path.as_str()).collect())
        .unwrap_or_default()
}

#[test]
fn count_names_compiled_builds_under_their_own_group_in_text_and_json() {
    let dir = fixture(true);
    let control = fixture(false);
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    let plain = count_repo(control.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    assert_eq!(
        (count.total_files, count.total_lines),
        (plain.total_files, plain.total_lines),
        "none of the four is counted"
    );
    assert_eq!(
        group_paths(&count, COMPILED),
        ["java/Main.class", "lib/App.dll"]
    );
    assert_eq!(group_paths(&count, BINARY), ["logo.png"]);
    assert_eq!(group_paths(&count, UNRECOGNIZED), ["a.zzz"]);

    let text = count.to_text();
    assert!(
        text.contains(&format!(
            "not read, {COMPILED} (2 files, by type: 1 .class, 1 .dll): java/Main.class; \
             lib/App.dll\n"
        )),
        "{text}"
    );
    assert!(
        text.contains("not read, File type not recognized (1 file, by type: 1 .zzz): a.zzz\n"),
        "{text}"
    );

    let json = serde_json::to_value(&count).unwrap();
    let reasons: Vec<&str> = json["not_read"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["reason"].as_str().unwrap())
        .collect();
    assert_eq!(reasons, [BINARY, COMPILED, UNRECOGNIZED], "{json}");
}

#[tokio::test]
async fn the_pre_start_check_names_each_compiled_type_under_the_new_group() {
    let dir = fixture(true);
    let sources = vec![(SPEC.to_string(), dir.path().to_path_buf())];

    // The command line's warning.
    let (refusal, warnings) =
        camerata_server::onboard::scope::start_checks(&sources, &ScanScope::none()).await;
    assert_eq!(refusal, None, "no group holds a start");
    for line in [
        format!(
            "{COMPILED} (.class, 1 file). Not read for the inspection, billed or searched for \
             secrets: app/java/Main.class."
        ),
        format!(
            "{COMPILED} (.dll, 1 file). Not read for the inspection, billed or searched for \
             secrets: app/lib/App.dll."
        ),
    ] {
        assert!(warnings.contains(&line), "missing {line:?} in {warnings:?}");
    }

    // The preflight wire the app's pre-start check is drawn from: binary types first, then the
    // compiled types, then the types nobody has listed.
    let facts =
        camerata_server::preflight::gather_scan_facts(&sources, &[], None, &ScanScope::none())
            .await;
    let rows = camerata_server::preflight::repo_sizes(&[SPEC.to_string()], &facts, &[], None);
    let row = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(
        row["unrecognized_types"],
        serde_json::json!([
            {"line": format!("{BINARY} (.png, 1 file)"), "paths": ["app/logo.png"]},
            {"line": format!("{COMPILED} (.class, 1 file)"), "paths": ["app/java/Main.class"]},
            {"line": format!("{COMPILED} (.dll, 1 file)"), "paths": ["app/lib/App.dll"]},
            {"line": "File type not recognized (.zzz, 1 file)", "paths": ["app/a.zzz"]},
        ]),
        "{row}"
    );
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
async fn coverage_names_the_compiled_group_and_lists_its_rows_before_the_binary_rows() {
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
            ("java/Main.class", COMPILED),
            ("lib/App.dll", COMPILED),
            ("logo.png", BINARY),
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
            format!("{COMPILED} (.class, 1 file)").as_str(),
            format!("{COMPILED} (.dll, 1 file)").as_str(),
            "File type not recognized (.zzz, 1 file)",
        ]
    );
    let summary = gaps.skipped_summary.clone().unwrap();
    assert!(
        summary.starts_with(
            "4 files were not read for the inspection: 1 of images, fonts and other binary files \
             (not code), 2 of compiled code and packaged builds (not source code), 1 of a file \
             type not recognized. 4 files were not searched for secrets: 1 of images, fonts and \
             other binary files (not code), 2 of compiled code and packaged builds (not source \
             code), 1 of a file type not recognized."
        ),
        "{summary}"
    );
}
