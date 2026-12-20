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
    inspect_with(dir, scope, true).await
}

async fn inspect_with(
    dir: &std::path::Path,
    scope: ScanScope,
    floor: bool,
) -> crate::onboard::ScanReport {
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
        floor,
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
            "Build output, vendored code and lockfiles are not read for the inspection, billed or counted, and their contents were searched for secrets by pattern checks, with no model call: 1 generated file (by name or folder), 2 files of vendored code or installed dependencies and 1 lockfile."
        ),
        "{summary}"
    );
    assert!(
        summary.contains("A file over 20 MB or not text is not searched"),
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
                reference: false,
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

// ── Round 2 (Fable review) ────────────────────────────────────────────────────────────────────

fn git(dir: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// A real git checkout: what is committed is searched, whether or not a later `.gitignore` rule
/// covers it (tracked but ignored); what is untracked and not ignored is searched too; what is
/// ignored and never committed is not walked.
#[test]
fn a_real_git_checkout_searches_committed_and_tracked_but_ignored_files_and_not_ignored_untracked_ones(
) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "t@example.com"]);
    git(root, &["config", "user.name", "T"]);
    write(root, "src/lib.rs", "fn ok() {}\n");
    write(root, ".gitignore", "dist/\nnode_modules/\n");
    write(
        root,
        "vendor/acme-lib/index.js",
        with_token_on_line(1, &token(21)),
    );
    write(root, "dist/tracked.js", with_token_on_line(1, &token(22)));
    git(root, &["add", "src", ".gitignore", "vendor"]);
    // Tracked although `.gitignore` covers it: added by force.
    git(root, &["add", "-f", "dist/tracked.js"]);
    git(root, &["commit", "-q", "-m", "committed"]);
    // Ignored and never committed: not walked. Untracked and not ignored: walked.
    write(
        root,
        "node_modules/acme-pkg/index.js",
        with_token_on_line(1, &token(23)),
    );
    write(
        root,
        "dist/untracked-ignored.js",
        with_token_on_line(1, &token(24)),
    );
    write(
        root,
        "build/untracked.js",
        with_token_on_line(1, &token(25)),
    );
    let got = files::read_local_repo_files(root, &RepoScope::none()).unwrap();
    let named: Vec<&str> = got.secret_only.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        named,
        ["build/untracked.js", "dist/tracked.js", "vendor/acme-lib/index.js"],
        "committed, tracked-but-ignored and untracked-not-ignored are searched; ignored untracked are not"
    );
}

/// The per-repository list limit: past it the walk counts and names none, and the search says the
/// rest were met and not searched.
#[test]
fn past_the_list_limit_files_are_counted_not_named_and_not_searched() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    for i in 0..5 {
        write(
            dir.path(),
            &format!("node_modules/acme-{i}/index.js"),
            with_token_on_line(1, &token(30 + i)),
        );
    }
    let got = files::with_secret_only_limit(2, || {
        files::read_local_repo_files(dir.path(), &RepoScope::none()).unwrap()
    });
    assert_eq!(got.secret_only.len(), 2);
    assert_eq!(got.secret_only_unnamed.vendored.files, 3);
    let mut used = 0;
    let r = search(
        dir.path(),
        "me/api",
        &got.secret_only,
        &got.secret_only_unnamed,
        &mut used,
        MAX_SECRET_ONLY_TOTAL_BYTES,
    );
    assert_eq!(
        (r.totals.vendored.files, r.totals.vendored.searched),
        (5, 2)
    );
    assert_eq!(r.totals.vendored.unsearched(), 3);
    let text = coverage_sentence(&r.totals).unwrap();
    assert!(
        text.contains("5 files of vendored code or installed dependencies (3 not searched)"),
        "{text}"
    );
}

/// One byte budget across repos: what the first repo spent is not there for the second.
#[test]
fn the_budget_is_shared_across_repos() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let mk = |root: &std::path::Path| {
        write(
            root,
            "node_modules/acme/index.js",
            with_token_on_line(1, &token(40)),
        );
        SecretOnlyFile {
            path: "node_modules/acme/index.js".to_string(),
            class: SecretOnlyClass::Vendored,
            reference: false,
            bytes: std::fs::metadata(root.join("node_modules/acme/index.js"))
                .unwrap()
                .len(),
        }
    };
    let (fa, fb) = (mk(a.path()), mk(b.path()));
    let budget = fa.bytes + fb.bytes / 2;
    let mut used = 0;
    let none = SecretOnlyTotals::default();
    let ra = search(a.path(), "o/a", &[fa], &none, &mut used, budget);
    let rb = search(b.path(), "o/b", &[fb], &none, &mut used, budget);
    assert_eq!(ra.totals.vendored.searched, 1);
    assert_eq!(
        rb.totals.vendored.searched, 0,
        "the second repo's file does not fit"
    );
    assert!(rb.findings.is_empty());
}

/// Every read is charged to the budget, even a file that turns out not to be text.
#[test]
fn a_file_that_is_not_text_still_spends_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "node_modules/a-binary/index.js",
        vec![0xFFu8; 100],
    );
    write(
        dir.path(),
        "node_modules/b-text/index.js",
        with_token_on_line(1, &token(41)),
    );
    let text_len = std::fs::metadata(dir.path().join("node_modules/b-text/index.js"))
        .unwrap()
        .len();
    let named = vec![
        SecretOnlyFile {
            path: "node_modules/a-binary/index.js".to_string(),
            class: SecretOnlyClass::Vendored,
            reference: false,
            bytes: 100,
        },
        SecretOnlyFile {
            path: "node_modules/b-text/index.js".to_string(),
            class: SecretOnlyClass::Vendored,
            reference: false,
            bytes: text_len,
        },
    ];
    let mut used = 0;
    let r = search(
        dir.path(),
        "me/api",
        &named,
        &SecretOnlyTotals::default(),
        &mut used,
        100 + text_len - 1,
    );
    assert_eq!(used, 100, "the unreadable file was charged");
    assert_eq!(
        r.totals.vendored.searched, 0,
        "the text file no longer fits"
    );
    assert!(r.findings.is_empty());
}

/// A search task that panics keeps the budget the run had, is not marked as having run, and says why.
#[tokio::test]
async fn a_panicking_search_task_keeps_the_prior_budget_and_is_not_claimed() {
    let joined =
        tokio::task::spawn_blocking(|| -> (SecretOnlyResult, u64) { panic!("boom") }).await;
    let (result, used, failure) = settle_join(joined, 777);
    assert_eq!(used, 777, "the budget spent before is kept, not reset");
    assert!(!result.totals.ran, "no claim for these files");
    assert!(result.findings.is_empty());
    assert!(failure.unwrap().contains("were not searched in this repo"));
}

/// A row is never in the report without its rule's count, even for a rule the scan never recorded.
#[test]
fn a_rule_the_scan_never_recorded_still_gets_its_count_when_rows_are_added() {
    let mut ledger = crate::scan_ledger::ScanLedger::new();
    ledger.add_rule_rows("me/api", "SEC-NO-VENDOR-TOKEN-1", 2);
    let e = ledger
        .rule_for_repo("SEC-NO-VENDOR-TOKEN-1", "me/api")
        .expect("recorded");
    assert_eq!(e.findings_emitted, 2);
    ledger.add_rule_rows("me/api", "SEC-NO-VENDOR-TOKEN-1", 1);
    assert_eq!(
        ledger
            .rule_for_repo("SEC-NO-VENDOR-TOKEN-1", "me/api")
            .unwrap()
            .findings_emitted,
        3
    );
}

/// The Coverage sentence says "not searched" for what was not opened, claims no model call for the
/// searched files, and states the reference-text exception only when generated files were met.
#[test]
fn the_coverage_sentence_says_what_is_true_about_the_model_and_about_files_not_opened() {
    use crate::scan_ledger::ClassSearch;
    let totals = SecretOnlyTotals {
        generated: ClassSearch {
            files: 2,
            searched: 1,
        },
        vendored: ClassSearch {
            files: 1,
            searched: 1,
        },
        lockfile: ClassSearch::default(),
        ran: true,
        reference_files: 1,
    };
    let text = coverage_sentence(&totals).unwrap();
    assert!(text.contains("with no model call"), "{text}");
    assert!(!text.contains("never by the model"), "{text}");
    assert!(!text.contains("checked by name"), "{text}");
    assert!(
        text.contains("2 generated files (by name or folder) (1 not searched)"),
        "{text}"
    );
    assert!(text.contains(REFERENCE_TEXT_SENTENCE), "{text}");
    let only_vendored = SecretOnlyTotals {
        generated: ClassSearch::default(),
        reference_files: 0,
        ..totals
    };
    assert!(!coverage_sentence(&only_vendored)
        .unwrap()
        .contains(REFERENCE_TEXT_SENTENCE));
}

/// The `.gitignore` matcher is built once per call, however many rows there are.
#[test]
fn the_gitignore_matcher_is_built_once_for_all_rows() {
    let files = vec![(".gitignore".to_string(), "*.js\n".to_string())];
    let mut rows: Vec<crate::onboard::Finding> = (0..6)
        .map(|i| crate::onboard::Finding {
            repo: "me/api".to_string(),
            path: format!("dist/f{i}.js"),
            line: 1,
            rule_id: "SEC-NO-VENDOR-TOKEN-1".to_string(),
            snippet: "ghp_...".to_string(),
            ..Default::default()
        })
        .collect();
    let before = crate::onboard::audit::GITIGNORE_BUILDS.with(std::cell::Cell::get);
    crate::onboard::audit::enrich_secret_context(&mut rows, &files);
    let built = crate::onboard::audit::GITIGNORE_BUILDS.with(std::cell::Cell::get) - before;
    assert_eq!(built, 1);
    assert!(rows
        .iter()
        .all(|f| f.captures["gitignore-status"].contains("already listed")));
}

/// A run with the floor off did not search these files, and the method text says so.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_with_the_floor_off_claims_no_search_in_its_method_text() {
    let dir = fixture(true);
    let off = inspect_with(dir.path(), ScanScope::none(), false).await;
    assert!(!off.ledger.input().skipped_totals.secret_only.ran);
    let on = inspect(dir.path(), ScanScope::none()).await;
    assert!(on.ledger.input().skipped_totals.secret_only.ran);
    let note = |r: &crate::onboard::ScanReport| {
        let opts = crate::report_export::ReportOptions::default();
        let reviewed = crate::report_export::ReviewedReport::unreviewed(
            &r.clone().seal(),
            &std::collections::HashMap::new(),
        );
        crate::report_export::build_report_json(&reviewed, None, &opts)
            .methodology
            .deterministic_note
    };
    assert!(
        note(&off).contains("were not searched for secrets in this run"),
        "{}",
        note(&off)
    );
    assert!(!note(&off).contains("Coverage states how many of them"));
    assert!(note(&on)
        .contains("Coverage states how many of them the pattern checks for secrets searched"));
}

/// The reference-text sentence is stated only when a file the architectural check may be given
/// was met: a `dist/` bundle alone does not get it, a `.gen.ts` file does.
#[test]
fn the_reference_text_sentence_needs_a_file_the_architectural_check_can_be_given() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    write(
        dir.path(),
        "dist/app.min.js",
        with_token_on_line(1, &token(50)),
    );
    let dist = files::read_local_repo_files(dir.path(), &RepoScope::none()).unwrap();
    let mut used = 0;
    let r = search(
        dir.path(),
        "me/api",
        &dist.secret_only,
        &dist.secret_only_unnamed,
        &mut used,
        MAX_SECRET_ONLY_TOTAL_BYTES,
    );
    assert_eq!(r.totals.generated.files, 1);
    assert!(
        !coverage_sentence(&r.totals)
            .unwrap()
            .contains(REFERENCE_TEXT_SENTENCE),
        "a dist-only repo does not get the reference-text sentence"
    );
    write(
        dir.path(),
        "src/routeTree.gen.ts",
        with_token_on_line(1, &token(51)),
    );
    let with_gen = files::read_local_repo_files(dir.path(), &RepoScope::none()).unwrap();
    let mut used = 0;
    let r = search(
        dir.path(),
        "me/api",
        &with_gen.secret_only,
        &with_gen.secret_only_unnamed,
        &mut used,
        MAX_SECRET_ONLY_TOTAL_BYTES,
    );
    assert_eq!(r.totals.reference_files, 1);
    assert!(coverage_sentence(&r.totals)
        .unwrap()
        .contains(REFERENCE_TEXT_SENTENCE));
}

/// The method text has three states: ran and met some, ran and met none, did not run.
#[test]
fn the_method_text_says_met_none_when_the_search_ran_over_nothing() {
    let none_met = files::inspected_types_sentence(Some(false));
    assert!(
        none_met.contains("the secret search met none of them in this run"),
        "{none_met}"
    );
    assert!(!none_met.contains("Coverage states how many"), "{none_met}");
}

/// A search task that stopped is a failed pass Coverage lists, though it recorded no file count.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_secret_search_is_listed_in_coverage() {
    let dir = fixture(true);
    let mut report = inspect(dir.path(), ScanScope::none()).await;
    let joined =
        tokio::task::spawn_blocking(|| -> (SecretOnlyResult, u64) { panic!("boom") }).await;
    let (_, _, failure) = settle_join(joined, 0);
    report
        .failed_passes
        .push(failed_pass("me/api", failure.unwrap()));
    let gaps = crate::report_export::coverage_gaps::coverage_gaps(&report);
    assert!(
        gaps.failed_ai_passes
            .iter()
            .any(|l| l.contains(FAILED_PASS_NAME) && l.contains("pass failed")),
        "{:?}",
        gaps.failed_ai_passes
    );
}

/// A named file that is now a link is never opened, so it is not charged to the budget.
#[cfg(unix)]
#[test]
fn a_link_is_not_charged_to_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "real.js", "var a = 1;\n");
    std::fs::create_dir_all(dir.path().join("node_modules/acme")).unwrap();
    std::os::unix::fs::symlink(
        dir.path().join("real.js"),
        dir.path().join("node_modules/acme/index.js"),
    )
    .unwrap();
    let named = vec![SecretOnlyFile {
        path: "node_modules/acme/index.js".to_string(),
        class: SecretOnlyClass::Vendored,
        reference: false,
        bytes: 500,
    }];
    let mut used = 0;
    let r = search(
        dir.path(),
        "me/api",
        &named,
        &SecretOnlyTotals::default(),
        &mut used,
        10_000,
    );
    assert_eq!(used, 0, "never opened, so never charged");
    assert_eq!(
        (r.totals.vendored.files, r.totals.vendored.searched),
        (1, 0)
    );
}
