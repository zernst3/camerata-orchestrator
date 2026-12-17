#![allow(clippy::unwrap_used)]
//! END-TO-END (#855, #856 story 1): Coverage never silently drops a file type or a stack with no
//! rules of its own. A smart contract file (`contracts/Token.sol`) is listed as "Smart contract
//! code (outside this inspection)", a file of a type nothing reads (`a.zzz`) as "File type not
//! recognized", in `camerata count` (text and JSON), the pre-start check (the command line
//! warning and the preflight wire the app reads) and Coverage; neither is counted. A detected
//! stack with no rule group of its own (Kotlin, a blockchain client) gets a "read under the
//! general rules only" line; a repo whose stacks all have rule groups gets none. Every repo is a
//! made-up fixture in a temp folder.

use std::path::Path;

use camerata_server::ai_audit::ScanMode;
use camerata_server::onboard::count::count_repo;
use camerata_server::onboard::scope::ScanScope;
use camerata_server::onboard::{self, SelectedRule};

const RULE: &str = "ARCH-DEAD-CODE-1";
const SPEC: &str = "acme/app";
const SMART: &str = "Smart contract code (outside this inspection)";
const UNRECOGNIZED: &str = "File type not recognized";
const KOTLIN: &str = "Kotlin: read under the general rules only; no rules written for Kotlin yet.";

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

/// A committed repo of `files`.
fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (rel, body) in files {
        write(root, rel, body);
    }
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "coverage-e2e@example.test"]);
    git(root, &["config", "user.name", "Coverage E2E"]);
    git(root, &["add", "-f", "."]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// Normal TypeScript code, plus (when `with_unread`) the smart contract file and the file of a
/// type nothing reads. Without them it is the control the counted total is compared against.
fn fixture(with_unread: bool) -> tempfile::TempDir {
    let mut files = vec![
        (
            "package.json",
            r#"{"private":true,"dependencies":{"react":"^18"}}"#,
        ),
        (
            "src/app.tsx",
            "import './wired';\nexport const A = () => null;\n",
        ),
        ("src/wired.ts", "export const wired = 1;\n"),
    ];
    if with_unread {
        files.push((
            "contracts/Token.sol",
            "pragma solidity ^0.8.24;\ncontract Token {}\n",
        ));
        files.push(("a.zzz", "made-up notes\n"));
    }
    repo(&files)
}

async fn run(root: &Path) -> onboard::ScanReport {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
    let selected = vec![SelectedRule {
        id: RULE.to_string(),
        directive: "coverage e2e".to_string(),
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
fn count_lists_both_groups_in_text_and_json_and_counts_neither() {
    let dir = fixture(true);
    let control = fixture(false);
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    let plain = count_repo(control.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    assert_eq!(
        (count.total_files, count.total_lines),
        (plain.total_files, plain.total_lines),
        "neither file is counted"
    );
    assert_eq!(group_paths(&count, SMART), ["contracts/Token.sol"]);
    assert_eq!(group_paths(&count, UNRECOGNIZED), ["a.zzz"]);

    let text = count.to_text();
    assert!(
        text.contains(
            "not read, Smart contract code (outside this inspection) (1 file, by type: 1 .sol): \
             contracts/Token.sol\n"
        ),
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
    assert_eq!(reasons, [SMART, UNRECOGNIZED], "{json}");
    assert_eq!(groups[0]["files"][0]["path"], "contracts/Token.sol");
    assert_eq!(groups[1]["files"][0]["path"], "a.zzz");
    // The operator tally is unchanged beside it.
    assert_eq!(
        json["unclassified_types"],
        serde_json::json!([{"extension": ".zzz", "files": 1}]),
        "{json}"
    );
}

#[test]
fn count_states_the_general_rules_line_for_kotlin_and_a_blockchain_client() {
    let dir = repo(&[
        ("app/Main.kt", "fun main() {}\n"),
        ("package.json", r#"{"dependencies":{"ethers":"^6.13.0"}}"#),
    ]);
    let count = count_repo(dir.path(), &ScanScope::none().for_repo(SPEC)).unwrap();
    assert_eq!(
        count.general_rules_only,
        [
            KOTLIN,
            "Blockchain client (ethers): read under the general rules only; no blockchain rules \
             yet."
        ]
    );
    let text = count.to_text();
    assert!(text.contains(&format!("rules: {KOTLIN}\n")), "{text}");
    let json = serde_json::to_value(&count).unwrap();
    assert_eq!(json["general_rules_only"][0], KOTLIN, "{json}");
}

#[tokio::test]
async fn the_pre_start_check_lists_both_groups_and_never_holds_the_start() {
    let dir = fixture(true);
    let sources = vec![(SPEC.to_string(), dir.path().to_path_buf())];

    // The command line's warning.
    let (refusal, warnings) =
        camerata_server::onboard::scope::start_checks(&sources, &ScanScope::none()).await;
    assert_eq!(refusal, None, "neither group holds a start");
    for line in [
        "Smart contract code (outside this inspection): 1 file. Not read for the inspection, \
         billed or searched for secrets: app/contracts/Token.sol.",
        "File type not recognized (.zzz, 1 file). Not read for the inspection, billed or \
         searched for secrets: app/a.zzz.",
    ] {
        assert!(
            warnings.iter().any(|w| w == line),
            "missing {line:?} in {warnings:?}"
        );
    }

    // The preflight wire the app's pre-start check is drawn from.
    let facts =
        camerata_server::preflight::gather_scan_facts(&sources, &[], None, &ScanScope::none())
            .await;
    let rows = camerata_server::preflight::repo_sizes(&[SPEC.to_string()], &facts, &[], None);
    let row = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(
        row["smart_contract_paths"],
        serde_json::json!(["app/contracts/Token.sol"]),
        "{row}"
    );
    assert_eq!(
        row["unrecognized_types"],
        serde_json::json!([{"line": "File type not recognized (.zzz, 1 file)", "paths": ["app/a.zzz"]}]),
        "{row}"
    );
    // A smart contract file is not also listed as a type not inspected yet.
    assert_eq!(row["not_inspected_paths"], serde_json::json!([]), "{row}");
    // Not counted: the estimate is the code files alone.
    assert_eq!(row["files"], serde_json::json!(3), "{row}");
}

#[tokio::test]
async fn the_pre_start_check_states_the_general_rules_line() {
    let dir = repo(&[("app/Main.kt", "fun main() {}\n")]);
    let sources = vec![(SPEC.to_string(), dir.path().to_path_buf())];
    let facts =
        camerata_server::preflight::gather_scan_facts(&sources, &[], None, &ScanScope::none())
            .await;
    let rows = camerata_server::preflight::repo_sizes(&[SPEC.to_string()], &facts, &[], None);
    let row = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(
        row["general_rules_only"],
        serde_json::json!([KOTLIN]),
        "{row}"
    );
}

#[tokio::test]
async fn coverage_names_both_files_and_counts_neither() {
    let dir = fixture(true);
    let control = fixture(false);
    let report = run(dir.path()).await;
    let plain = run(control.path()).await;
    assert_eq!(
        (report.files_scanned, report.code_lines),
        (plain.files_scanned, plain.code_lines),
        "neither file is read or counted"
    );

    let gaps = camerata_server::report_export::coverage_gaps::coverage_gaps(&report);
    let rows: Vec<(&str, &str, &str)> = gaps
        .skipped_files
        .iter()
        .map(|r| (r.repo.as_str(), r.path.as_str(), r.reason.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            (SPEC, "contracts/Token.sol", SMART),
            (SPEC, "a.zzz", UNRECOGNIZED)
        ],
        "{:?}",
        gaps.skipped_files
    );
    let types: Vec<(&str, &str)> = gaps
        .unrecognized_types
        .iter()
        .map(|n| (n.repo.as_str(), n.text.as_str()))
        .collect();
    assert_eq!(types, [(SPEC, "File type not recognized (.zzz, 1 file)")]);
    let summary = gaps.skipped_summary.clone().unwrap();
    assert!(
        summary.starts_with(
            "2 files were not read for the inspection: 1 of smart contract code (outside this \
             inspection), 1 of a file type not recognized. 2 files were not searched for \
             secrets: 1 of smart contract code (outside this inspection), 1 of a file type not \
             recognized."
        ),
        "{summary}"
    );
    // The control has nothing to list.
    let plain_gaps = camerata_server::report_export::coverage_gaps::coverage_gaps(&plain);
    assert!(plain_gaps.skipped_files.is_empty(), "{plain_gaps:?}");
    assert!(plain_gaps.unrecognized_types.is_empty(), "{plain_gaps:?}");
}

#[tokio::test]
async fn coverage_carries_the_kotlin_line_for_a_kotlin_repo() {
    let dir = repo(&[("app/src/Main.kt", "fun main() {\n  println(\"hi\")\n}\n")]);
    let report = run(dir.path()).await;
    let gaps = camerata_server::report_export::coverage_gaps::coverage_gaps(&report);
    let lines: Vec<(&str, &str)> = gaps
        .general_rules_only
        .iter()
        .map(|n| (n.repo.as_str(), n.text.as_str()))
        .collect();
    assert_eq!(lines, [(SPEC, KOTLIN)]);
}

/// The negative case: every detected stack has a rule group of its own, so Coverage carries no
/// "general rules only" line. It fails if the line were printed for every repo.
#[tokio::test]
async fn coverage_carries_no_general_rules_line_when_every_stack_has_rule_groups() {
    let dir = fixture(false);
    let report = run(dir.path()).await;
    let stack = report.stacks.iter().find(|s| s.repo == SPEC).unwrap();
    assert!(
        stack.languages.iter().any(|l| l == "TypeScript")
            && stack.frameworks.iter().any(|f| f == "React"),
        "{stack:?}"
    );
    let gaps = camerata_server::report_export::coverage_gaps::coverage_gaps(&report);
    assert!(
        gaps.general_rules_only.is_empty(),
        "{:?}",
        gaps.general_rules_only
    );
}
