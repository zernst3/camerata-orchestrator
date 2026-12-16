#![allow(clippy::unwrap_used)]
//! END-TO-END (#862): stack detection reads `go.mod` and `pom.xml` through the real walk, so Go
//! and Spring framework detection fire from their manifests, and neither manifest is listed under
//! "File type not recognized". Every repo is a made-up fixture in a temp folder.

use std::path::Path;

use camerata_server::onboard::count::count_repo;
use camerata_server::onboard::scope::ScanScope;
use camerata_ui_core::scan::chain_stack::framework_display;

const SPEC: &str = "acme/app";
const UNRECOGNIZED: &str = "File type not recognized";
const VERSIONS_ONLY: &str = "this file type is not inspected yet; only its declared runtime and \
                             package versions are checked";
const GO_MOD: &str = "module example.com/acme/donate\n\ngo 1.22\n\nrequire (\n\tgithub.com/ethereum/go-ethereum v1.14.0\n\tgithub.com/gin-gonic/gin v1.9.1\n)\n";
const POM: &str = "<project>\n  <modelVersion>4.0.0</modelVersion>\n  <groupId>com.acme</groupId>\n  <artifactId>acme-api</artifactId>\n  <version>1.0.0</version>\n  <dependencies>\n    <dependency>\n      <groupId>org.springframework.boot</groupId>\n      <artifactId>spring-boot-starter-web</artifactId>\n    </dependency>\n  </dependencies>\n</project>\n";

fn write(root: &Path, rel: &str, content: &str) {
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

/// A committed repo with a Go service (`go.mod` requiring go-ethereum and Gin) and a Java service
/// (`pom.xml` naming a Spring Boot starter).
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (rel, body) in [
        ("go.mod", GO_MOD),
        ("main.go", "package main\n\nfunc main() {}\n"),
        ("api/pom.xml", POM),
        (
            "api/src/main/java/com/acme/App.java",
            "package com.acme;\n\npublic class App {}\n",
        ),
    ] {
        write(root, rel, body);
    }
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "stack-e2e@example.test"]);
    git(root, &["config", "user.name", "Stack E2E"]);
    git(root, &["add", "-f", "."]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// The stack row of Inspection setup: every framework as the row shows it.
async fn stack_row(root: &Path) -> Vec<String> {
    let report = camerata_server::onboard::scan_repos(
        &[(SPEC.to_string(), root.to_path_buf())],
        Vec::new(),
        &ScanScope::none(),
    )
    .await;
    let stack = report.stacks.into_iter().next().expect("one stack");
    stack
        .frameworks
        .iter()
        .map(|f| framework_display(f, &stack.chain_libraries))
        .collect()
}

#[tokio::test]
async fn go_mod_requiring_go_ethereum_shows_the_blockchain_client_and_go_frameworks() {
    let dir = fixture();
    let row = stack_row(dir.path()).await;
    for want in ["Blockchain client (go-ethereum)", "Go modules", "Gin"] {
        assert!(row.iter().any(|f| f == want), "missing {want:?} in {row:?}");
    }
}

#[tokio::test]
async fn pom_xml_naming_spring_boot_starter_shows_spring() {
    let dir = fixture();
    let row = stack_row(dir.path()).await;
    assert!(row.iter().any(|f| f == "Spring"), "{row:?}");
}

#[test]
fn neither_manifest_is_listed_as_a_file_type_not_recognized() {
    let dir = fixture();
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    let listed: Vec<&str> = count
        .not_read
        .iter()
        .filter(|g| g.reason == UNRECOGNIZED)
        .flat_map(|g| g.files.iter().map(|f| f.path.as_str()))
        .collect();
    assert!(listed.is_empty(), "{listed:?}");
    // `go.mod` is still listed, never dropped: it is not inspected, and the runtime audit reads
    // its `go` directive. `pom.xml` is an admitted file, read and counted.
    let versions_only: Vec<&str> = count
        .not_read
        .iter()
        .filter(|g| g.reason == VERSIONS_ONLY)
        .flat_map(|g| g.files.iter().map(|f| f.path.as_str()))
        .collect();
    assert_eq!(versions_only, ["go.mod"], "{:?}", count.not_read);
    assert_eq!(count.total_files, 3, "main.go, App.java and pom.xml");
    let text = count.to_text();
    assert!(!text.contains(UNRECOGNIZED), "{text}");
    let json = serde_json::to_value(&count).unwrap();
    assert_eq!(json["unclassified_types"], serde_json::json!([]), "{json}");
}

#[tokio::test]
async fn the_pre_start_check_lists_neither_manifest() {
    let dir = fixture();
    let sources = vec![(SPEC.to_string(), dir.path().to_path_buf())];
    let facts =
        camerata_server::preflight::gather_scan_facts(&sources, &[], None, &ScanScope::none())
            .await;
    let rows = camerata_server::preflight::repo_sizes(&[SPEC.to_string()], &facts, &[], None);
    let row = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(row["unrecognized_types"], serde_json::json!([]), "{row}");
}
