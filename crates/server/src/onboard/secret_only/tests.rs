//! #619: the secret search over generated files (by name or folder), vendored code including a
//! committed `node_modules`, and lockfiles. Every secret planted here is an obviously fake token
//! of the shape the existing secret tests use; none is a live key.

use super::*;
use crate::onboard::scope::{RepoScope, ScanScope};
use crate::scan_ledger::SecretOnlyTotals;

/// An obviously fake vendor token, different for each `n`.
fn token(n: u32) -> String {
    format!("ghp_{n:02}23456789012345678901234567890123456")
}

/// `line` (1-based) holds the token; every other line is filler.
fn with_token_on_line(line: usize, tok: &str) -> String {
    let mut out = String::new();
    for i in 1..line {
        out.push_str(&format!("var filler{i} = {i};\n"));
    }
    out.push_str(&format!("var secret = \"{tok}\";\n"));
    out.push_str("var after = 0;\n");
    out
}

fn write(root: &std::path::Path, rel: &str, content: impl AsRef<[u8]>) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

/// A repo with one hand-written file and a planted fake secret in each class, plus one in an
/// agreed exclusion. `git` makes the folder a git repo (the gitignore-aware walk).
fn fixture(git: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    if git {
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    }
    write(dir.path(), "src/lib.rs", "fn ok() {}\n");
    write(
        dir.path(),
        "dist/app.bundle.js",
        with_token_on_line(3, &token(1)),
    );
    write(
        dir.path(),
        "vendor/acme-lib/index.js",
        with_token_on_line(4, &token(2)),
    );
    write(
        dir.path(),
        "node_modules/acme-pkg/index.js",
        with_token_on_line(2, &token(3)),
    );
    // A realistic lockfile: integrity hashes are not secrets, the planted token on line 6 is.
    let integrity = format!("sha512-{}==", "AbCd0123".repeat(10));
    write(
        dir.path(),
        "package-lock.json",
        format!(
            "{{\n  \"name\": \"acme-app\",\n  \"packages\": {{\n    \"node_modules/acme-pkg\": {{\n      \"integrity\": \"{integrity}\",\n      \"resolved\": \"https://registry.example.test/acme-pkg-1.0.0.tgz?token={}\"\n    }}\n  }}\n}}\n",
            token(4)
        ),
    );
    write(
        dir.path(),
        "vendor/acme-excluded/secret.js",
        with_token_on_line(1, &token(5)),
    );
    dir
}

fn excluding_the_agreed_folder() -> RepoScope {
    ScanScope::from_patterns(&["api/vendor/acme-excluded".to_string()])
        .unwrap()
        .for_repo("me/api")
}

async fn inspect(dir: &std::path::Path, scope: ScanScope) -> crate::onboard::ScanReport {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let sources = vec![("me/api".to_string(), dir.to_path_buf())];
    let controls = crate::cost_cap::RunControls {
        scope,
        ..Default::default()
    };
    let (report, _manifest) = crate::onboard::audit_repos_controlled(
        &crate::credentials::MemoryCredentialStore::new(),
        &sources,
        &[],
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false,
        true,
        None,
        crate::llm::BackendResolution::Api,
        None,
        &std::collections::HashMap::new(),
        controls,
    )
    .await;
    report
}

fn token_rows<'a>(
    report: &'a crate::onboard::ScanReport,
    path: &str,
) -> Vec<&'a crate::onboard::Finding> {
    report
        .findings
        .iter()
        .filter(|f| f.path == path && f.rule_id == "SEC-NO-VENDOR-TOKEN-1")
        .collect()
}

#[test]
fn the_walk_names_each_class_for_the_secret_search_and_keeps_them_out_of_the_files() {
    let dir = fixture(true);
    let got = files::read_local_repo_files(dir.path(), &excluding_the_agreed_folder()).unwrap();
    let named: Vec<(&str, SecretOnlyClass)> = got
        .secret_only
        .iter()
        .map(|f| (f.path.as_str(), f.class))
        .collect();
    assert_eq!(
        named,
        [
            ("dist/app.bundle.js", SecretOnlyClass::Generated),
            ("node_modules/acme-pkg/index.js", SecretOnlyClass::Vendored),
            ("package-lock.json", SecretOnlyClass::Lockfile),
            ("vendor/acme-lib/index.js", SecretOnlyClass::Vendored),
        ],
        "the agreed exclusion is not named, and nothing else is"
    );
    let read: Vec<&str> = got.files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(read, ["src/lib.rs"], "only the hand-written file is read");
    assert_eq!(
        got.excluded_by_agreement,
        ["vendor/acme-excluded/secret.js"]
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn planted_secrets_in_build_output_vendored_code_node_modules_and_a_lockfile_are_found_with_file_and_line(
) {
    let dir = fixture(true);
    let report = inspect(
        dir.path(),
        ScanScope::from_patterns(&["api/vendor/acme-excluded".to_string()]).unwrap(),
    )
    .await;
    for (path, line) in [
        ("dist/app.bundle.js", 3),
        ("vendor/acme-lib/index.js", 4),
        ("node_modules/acme-pkg/index.js", 2),
        ("package-lock.json", 6),
    ] {
        let rows = token_rows(&report, path);
        assert_eq!(rows.len(), 1, "{path}: one row, got {rows:?}");
        assert_eq!(rows[0].line, line, "{path}: the planted line");
        assert_eq!(rows[0].repo, "me/api");
        assert!(
            rows[0].captures.contains_key("secret-kind"),
            "{path}: enriched"
        );
    }
    // The agreed exclusion is not searched, by name or by content.
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.path.contains("acme-excluded")),
        "an agreed exclusion stays out of every check"
    );
    // The lockfile's integrity hash (line 5) is not a secret: every row there is the planted
    // token's line.
    assert!(
        report
            .findings
            .iter()
            .filter(|f| f.path == "package-lock.json")
            .all(|f| f.line == 6),
        "{:?}",
        report
            .findings
            .iter()
            .filter(|f| f.path == "package-lock.json")
            .map(|f| (&f.rule_id, f.line))
            .collect::<Vec<_>>()
    );
    // None of it is read, counted or billed.
    assert_eq!(
        report.files_scanned, 1,
        "only src/lib.rs is read and counted"
    );
    let json = serde_json::to_string(&report).unwrap();
    for n in 1..=5 {
        assert!(!json.contains(&token(n)), "no raw token {n} in the report");
    }
}

/// A folder that is not a git checkout cannot say which build or dependency folders are committed,
/// so only the files named by what they are (a lockfile, a minified bundle) are searched there.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_folder_that_is_not_a_git_checkout_searches_lockfiles_but_not_installed_folders() {
    let dir = fixture(false);
    let report = inspect(
        dir.path(),
        ScanScope::from_patterns(&["api/vendor/acme-excluded".to_string()]).unwrap(),
    )
    .await;
    assert_eq!(token_rows(&report, "package-lock.json").len(), 1);
    for path in [
        "dist/app.bundle.js",
        "vendor/acme-lib/index.js",
        "node_modules/acme-pkg/index.js",
    ] {
        assert!(token_rows(&report, path).is_empty(), "{path}");
    }
    assert!(!report
        .findings
        .iter()
        .any(|f| f.path.contains("acme-excluded")));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_ledger_and_coverage_say_what_each_class_got() {
    let dir = fixture(true);
    let report = inspect(
        dir.path(),
        ScanScope::from_patterns(&["api/vendor/acme-excluded".to_string()]).unwrap(),
    )
    .await;
    let t = report.ledger.input().skipped_totals.secret_only;
    assert_eq!((t.generated.files, t.generated.searched), (1, 1));
    assert_eq!((t.vendored.files, t.vendored.searched), (2, 2));
    assert_eq!((t.lockfile.files, t.lockfile.searched), (1, 1));
    let summary = crate::report_export::coverage_gaps::coverage_gaps(&report)
        .skipped_summary
        .expect("the pruned files are stated");
    assert!(
        summary.contains(
            "Build output, vendored code and lockfiles are not read for the inspection, billed or counted, and their contents were searched for secrets by pattern checks, never by the model: 1 generated file (by name or folder), 2 files of vendored code or installed dependencies and 1 lockfile."
        ),
        "{summary}"
    );
    assert!(
        summary.contains("A file over 20 MB or not text is checked by name only"),
        "{summary}"
    );
}

#[test]
fn files_over_the_ceiling_binary_files_and_version_control_data_are_checked_by_name_only_or_not_at_all(
) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    write(dir.path(), "src/lib.rs", "fn ok() {}\n");
    write(dir.path(), "dist/logo.png", vec![0u8; 2048]);
    write(dir.path(), ".git/hooks/pre-commit.sample", "#!/bin/sh\n");
    write(dir.path(), ".camerata-venv/lib/x.py", "x = 1\n");
    let big = dir.path().join("dist/huge.js");
    std::fs::create_dir_all(big.parent().unwrap()).unwrap();
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(files::MAX_SECRET_SCAN_BYTES as u64 + 1).unwrap();
    let got = files::read_local_repo_files(dir.path(), &RepoScope::none()).unwrap();
    assert!(got.secret_only.is_empty(), "{:?}", got.secret_only);
    assert_eq!(
        got.secret_only_unnamed.generated.files, 1,
        "the over-ceiling file is met and counted, never opened"
    );
}

#[test]
fn the_search_stops_at_the_byte_budget_in_path_order_and_counts_what_it_left() {
    let dir = tempfile::tempdir().unwrap();
    let named: Vec<SecretOnlyFile> = (0..3)
        .map(|i| {
            let path = format!("node_modules/acme-{i}/index.js");
            write(dir.path(), &path, with_token_on_line(1, &token(10 + i)));
            let bytes = std::fs::metadata(dir.path().join(&path)).unwrap().len();
            SecretOnlyFile {
                path,
                class: SecretOnlyClass::Vendored,
                bytes,
            }
        })
        .collect();
    let one = named[0].bytes;
    let mut used = 0;
    let r = search(
        dir.path(),
        "me/api",
        &named,
        &SecretOnlyTotals::default(),
        &mut used,
        one * 2,
    );
    assert_eq!(
        (r.totals.vendored.files, r.totals.vendored.searched),
        (3, 2)
    );
    assert_eq!(r.totals.vendored.unsearched(), 1);
    let paths: Vec<&str> = r.findings.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"node_modules/acme-0/index.js"));
    assert!(paths.contains(&"node_modules/acme-1/index.js"));
    assert!(
        !paths.contains(&"node_modules/acme-2/index.js"),
        "past the budget: not searched"
    );
    assert_eq!(used, one * 2);
}

#[test]
fn the_generated_file_label_states_what_a_header_marked_file_gets() {
    assert_eq!(
        camerata_api_types::audit::GENERATED_FILES_LABEL,
        "generated: searched for secrets and by the linters, not billed"
    );
    assert!(!camerata_api_types::audit::GENERATED_FILES_LABEL.contains("only"));
}

/// On-demand perf harness (not part of the suite): the time the secret search adds on a large
/// synthetic vendored tree, built here and never from the network. 20,000 package files of about
/// 10 KB each (200 MB, near the run budget) in a git-shaped folder, one fake token planted in the
/// last package. Prints the walk time with and without naming the files, and the search time.
/// Run: `cargo test -p camerata-server --lib secret_only_perf -- --ignored --nocapture`.
#[test]
#[ignore = "perf harness: builds a 200 MB synthetic vendored tree and prints timings"]
fn secret_only_perf_on_a_large_synthetic_vendored_tree() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    write(dir.path(), "src/lib.rs", "fn ok() {}\n");
    let line = "    var value = compute(options.alpha, options.beta) + helper(\"label\", 42); // vendored code\n";
    let body = line.repeat(110);
    let packages = 20_000usize;
    for i in 0..packages {
        let mut text = body.clone();
        if i == packages - 1 {
            text.push_str(&format!("var t = \"{}\";\n", token(7)));
        }
        write(
            dir.path(),
            &format!("node_modules/pkg-{i:05}/index.js"),
            text,
        );
    }
    let started = std::time::Instant::now();
    let got = files::read_local_repo_files(dir.path(), &RepoScope::none()).unwrap();
    let walk = started.elapsed();
    assert_eq!(got.secret_only.len(), packages);
    let started = std::time::Instant::now();
    let mut used = 0u64;
    let r = search(
        dir.path(),
        "me/api",
        &got.secret_only,
        &got.secret_only_unnamed,
        &mut used,
        MAX_SECRET_ONLY_TOTAL_BYTES,
    );
    let searched = started.elapsed();
    println!(
        "secret_only perf: {} files, {} MB: walk {:?} (includes naming them), search {:?}, {} files searched, {} rows",
        packages,
        used / (1024 * 1024),
        walk,
        searched,
        r.totals.vendored.searched,
        r.findings.len()
    );
    assert!(
        !r.findings.is_empty()
            && r.findings
                .iter()
                .all(|f| f.path == format!("node_modules/pkg-{:05}/index.js", packages - 1)),
        "the planted token in the last package is the only place a row comes from"
    );
}
