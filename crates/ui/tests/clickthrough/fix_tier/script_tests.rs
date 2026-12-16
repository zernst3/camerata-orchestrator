//! Unit tests of the stub script builder (#789): the only unit tests the story names. The merge
//! checks build each Family's branch in a real git repository made from the sealed commit's files
//! and merge the branches in both orders.

use std::path::Path;
use std::process::Command;

use super::script::{build, PullRequestEnd, Script};
use super::shop_planted::{self, Change, Fix, Severity, API, PACKAGE, WEB};

// ── a real repository of the sample ──────────────────────────────────────────────────────

/// `git <args>` in `dir` with no user or system configuration and a fixed made-up identity.
/// Whether it succeeded, and its output.
fn git(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Acme developer")
        .env("GIT_AUTHOR_EMAIL", "developer@example.com")
        .env("GIT_COMMITTER_NAME", "Acme developer")
        .env("GIT_COMMITTER_EMAIL", "developer@example.com")
        .env("GIT_AUTHOR_DATE", "2026-12-01T10:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-12-01T10:00:00Z")
        .output()
        .expect("git runs");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn git_ok(dir: &Path, args: &[&str]) {
    let (ok, text) = git(dir, args);
    assert!(ok, "git {args:?}: {text}");
}

/// A repository holding `repository`'s files at the sealed commit on `main`, and one branch per
/// entry of `branches` (name, files) made from it.
fn repository_with(
    repository: &str,
    branches: &[(String, &std::collections::BTreeMap<String, String>)],
) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let root = dir.path();
    git_ok(root, &["init", "-q", "-b", "main"]);
    for file in shop_planted::files_of(repository) {
        write(root, file.path, file.text);
    }
    git_ok(root, &["add", "-A"]);
    git_ok(root, &["commit", "-q", "-m", "the sealed commit"]);
    for (name, files) in branches {
        git_ok(root, &["checkout", "-q", "-b", name, "main"]);
        for (path, text) in *files {
            write(root, path, text);
        }
        git_ok(root, &["add", "-A"]);
        git_ok(root, &["commit", "-q", "-m", name]);
    }
    git_ok(root, &["checkout", "-q", "main"]);
    dir
}

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().expect("a parent")).expect("a folder");
    std::fs::write(full, text).expect("the file is written");
}

/// Whether `second` merges cleanly onto `main` after `first` was merged there.
fn merges_after(dir: &Path, first: &str, second: &str) -> bool {
    git_ok(dir, &["checkout", "-q", "-B", "probe", "main"]);
    git_ok(dir, &["merge", "-q", "--no-edit", first]);
    let (clean, _) = git(dir, &["merge", "-q", "--no-edit", second]);
    if !clean {
        git_ok(dir, &["merge", "--abort"]);
    }
    git_ok(dir, &["checkout", "-q", "main"]);
    clean
}

// ── the plan and the scripted builders ───────────────────────────────────────────────────

#[test]
fn the_planner_groups_the_included_fixes_and_joins_the_two_that_share_a_file() {
    let script = Script::shop_planted();
    let plan: Vec<(&str, &str, Vec<&str>)> = script
        .families
        .iter()
        .map(|f| (f.id.as_str(), f.repository, f.fixes.clone()))
        .collect();
    assert_eq!(
        plan,
        vec![
            ("F-1", API, vec!["Fix 1"]),
            ("F-2", API, vec!["Fix 2"]),
            ("F-3", WEB, vec!["Fix 3"]),
            ("F-4", WEB, vec!["Fix 4"]),
            ("F-5", WEB, vec!["Fix 5", "Fix 6"]),
        ]
    );
    assert_eq!(
        script.family("F-5").why_joined,
        vec!["both edit src/logger.ts".to_string()]
    );
    assert!(script.family("F-1").why_joined.is_empty());
}

#[test]
fn the_excluded_fix_is_in_no_family_and_its_change_is_on_no_branch() {
    let script = Script::shop_planted();
    assert_eq!(script.excluded, vec![shop_planted::EXCLUDED]);
    assert!(!script.included().contains(&shop_planted::EXCLUDED));
    assert_eq!(
        script.included(),
        vec!["Fix 1", "Fix 2", "Fix 3", "Fix 4", "Fix 5", "Fix 6"]
    );
    for family in &script.families {
        assert!(
            !family.files.contains_key("app/admin.py"),
            "{} writes the excluded Fix's file",
            family.id
        );
    }
    for delivery in &script.deliveries {
        assert!(!delivery.files.contains_key("app/admin.py"));
    }
}

#[test]
fn only_the_family_of_the_test_changing_fix_edits_an_existing_test() {
    let script = Script::shop_planted();
    let changing: Vec<(&str, Vec<String>)> = script
        .families
        .iter()
        .filter(|f| !f.changed_tests.is_empty())
        .map(|f| (f.id.as_str(), f.changed_tests.clone()))
        .collect();
    assert_eq!(
        changing,
        vec![("F-2", vec!["tests/test_auth.py".to_string()])]
    );
    assert_eq!(
        script.family_of(shop_planted::CHANGES_A_TEST).id,
        "F-2",
        "the sample's test-changing Fix is in that Family"
    );
    assert!(script.family("F-2").files["tests/test_auth.py"].contains("== 64"));
}

#[test]
fn only_the_family_of_the_fix_needing_a_decision_waits_for_the_owner() {
    let script = Script::shop_planted();
    let waiting: Vec<(&str, Vec<&str>)> = script
        .families
        .iter()
        .filter(|f| !f.needs_decision.is_empty())
        .map(|f| (f.id.as_str(), f.needs_decision.clone()))
        .collect();
    assert_eq!(waiting, vec![("F-5", vec![shop_planted::NEEDS_DECISION])]);
}

#[test]
fn critical_and_high_families_are_rechecked_at_once_and_the_rest_wait_for_the_batch() {
    let script = Script::shop_planted();
    let at_once: Vec<&str> = script
        .families
        .iter()
        .filter(|f| f.rechecked_at_once)
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(at_once, vec!["F-1", "F-2"]);
    let batch: Vec<&str> = script
        .recheck_batch()
        .iter()
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(batch, vec!["F-3", "F-5"], "after the pair is joined");
}

#[test]
fn the_sample_plants_one_problem_per_tier_in_two_repositories() {
    for tier in [
        Severity::Critical,
        Severity::High,
        Severity::Medium,
        Severity::Low,
    ] {
        assert!(
            PACKAGE.iter().any(|f| f.severity == tier),
            "no planted problem is {tier:?}"
        );
    }
    let repositories: std::collections::BTreeSet<&str> =
        PACKAGE.iter().map(|f| f.repository).collect();
    assert_eq!(repositories.len(), 2);
    assert_eq!(
        Script::shop_planted()
            .baselines
            .iter()
            .map(|b| b.repository)
            .collect::<Vec<_>>(),
        vec![WEB, API],
        "a baseline per repository"
    );
}

#[test]
fn the_baseline_row_reads_as_the_flow_writes_it() {
    let script = Script::shop_planted();
    let rows: Vec<String> = script.baselines.iter().map(|b| b.row_text()).collect();
    assert_eq!(
        rows,
        vec![
            "Test baseline: 1 passed, 1 failed (1 already failing)".to_string(),
            "Test baseline: 1 passed, 0 failed".to_string(),
        ]
    );
}

// ── the conflicting pair and the delivery ───────────────────────────────────────────────

#[test]
fn the_conflicting_pair_is_found_and_really_conflicts_in_either_order() {
    let script = Script::shop_planted();
    assert_eq!(script.conflicts.len(), 1, "{:?}", script.conflicts);
    let conflict = &script.conflicts[0];
    assert_eq!(
        (
            conflict.first.as_str(),
            conflict.second.as_str(),
            conflict.paths.clone()
        ),
        ("F-3", "F-4", vec![shop_planted::PAIR_OVERLAP.to_string()])
    );
    assert_eq!(
        (
            script
                .family_of(shop_planted::CONFLICTING_PAIR[0])
                .id
                .as_str(),
            script
                .family_of(shop_planted::CONFLICTING_PAIR[1])
                .id
                .as_str()
        ),
        ("F-3", "F-4")
    );
    // The planner predicted them apart: their findings live in different files.
    assert!(script.plan.families[2].writes != script.plan.families[3].writes);

    let (first, second) = (script.family("F-3"), script.family("F-4"));
    let repo = repository_with(
        WEB,
        &[("F-3".into(), &first.files), ("F-4".into(), &second.files)],
    );
    assert!(
        !merges_after(repo.path(), "F-3", "F-4"),
        "F-4 merged cleanly after F-3: the pair does not conflict"
    );
    assert!(
        !merges_after(repo.path(), "F-4", "F-3"),
        "F-3 merged cleanly after F-4: the pair does not conflict"
    );
}

#[test]
fn every_delivered_pull_request_merges_cleanly_whichever_is_merged_first() {
    let script = Script::shop_planted();
    let delivered: Vec<(&str, Option<&str>)> = script
        .deliveries
        .iter()
        .map(|d| (d.id.as_str(), d.joined_with.as_deref()))
        .collect();
    assert_eq!(
        delivered,
        vec![
            ("F-1", None),
            ("F-2", None),
            ("F-3", Some("F-4")),
            ("F-5", None)
        ]
    );
    let joined = &script.deliveries[2];
    assert_eq!(joined.fixes, vec!["Fix 3", "Fix 4"]);
    assert!(joined.files[shop_planted::PAIR_OVERLAP].contains("roundCents"));
    assert!(joined.files[shop_planted::PAIR_OVERLAP].contains("isAmount"));

    for repository in shop_planted::REPOSITORIES {
        let branches: Vec<(String, &std::collections::BTreeMap<String, String>)> = script
            .deliveries
            .iter()
            .filter(|d| d.repository == repository)
            .map(|d| (d.id.clone(), &d.files))
            .collect();
        let repo = repository_with(repository, &branches);
        for (i, (a, _)) in branches.iter().enumerate() {
            for (b, _) in &branches[i + 1..] {
                assert!(
                    merges_after(repo.path(), a, b),
                    "{b} does not merge cleanly after {a} in {repository}"
                );
                assert!(
                    merges_after(repo.path(), b, a),
                    "{a} does not merge cleanly after {b} in {repository}"
                );
            }
        }
    }
}

#[test]
fn each_delivery_gets_its_own_pull_request_and_the_one_holding_the_decision_is_closed() {
    let script = Script::shop_planted();
    let ends: Vec<(&str, u32, &str, PullRequestEnd)> = script
        .deliveries
        .iter()
        .map(|d| (d.id.as_str(), d.pull_request, d.url.as_str(), d.ends))
        .collect();
    assert_eq!(
        ends,
        vec![
            (
                "F-1",
                101,
                "https://github.com/acme/shop-api/pull/101",
                PullRequestEnd::Merged
            ),
            (
                "F-2",
                102,
                "https://github.com/acme/shop-api/pull/102",
                PullRequestEnd::Merged
            ),
            (
                "F-3",
                103,
                "https://github.com/acme/shop-web/pull/103",
                PullRequestEnd::Merged
            ),
            (
                "F-5",
                104,
                "https://github.com/acme/shop-web/pull/104",
                PullRequestEnd::ClosedWithoutMerging
            ),
        ]
    );
}

#[test]
fn the_same_sample_always_gives_the_same_script() {
    assert_eq!(Script::shop_planted(), Script::shop_planted());
    assert_eq!(
        build(PACKAGE, &[shop_planted::EXCLUDED]).expect("it builds"),
        Script::shop_planted()
    );
}

// ── it fails closed ──────────────────────────────────────────────────────────────────────

const MISSING: &[Change] = &[Change {
    path: "src/cart.ts",
    find: "text that is not in the file",
    replace: "anything",
}];

const TWICE: &[Change] = &[Change {
    path: "src/logger.ts",
    find: "console.log(",
    replace: "console.info(",
}];

const NO_SUCH_FILE: &[Change] = &[Change {
    path: "src/nowhere.ts",
    find: "x",
    replace: "y",
}];

fn with_changes(changes: &'static [Change]) -> Vec<Fix> {
    let mut package = PACKAGE.to_vec();
    package[2].changes = changes;
    package
}

#[test]
fn a_change_whose_text_is_not_there_once_is_refused_with_its_fix() {
    let err = build(&with_changes(MISSING), &[]).expect_err("refused");
    assert!(
        err.contains("Fix 3 changes src/cart.ts") && err.contains("0 times"),
        "{err}"
    );
    let err = build(&with_changes(TWICE), &[]).expect_err("refused");
    assert!(
        err.contains("Fix 3 changes src/logger.ts") && err.contains("2 times"),
        "{err}"
    );
    let err = build(&with_changes(NO_SUCH_FILE), &[]).expect_err("refused");
    assert_eq!(
        err,
        "Fix 3 changes src/nowhere.ts, which acme/shop-web does not have."
    );
}

#[test]
fn a_fix_named_twice_or_an_unknown_exclusion_is_refused() {
    let mut twice = PACKAGE.to_vec();
    twice.push(PACKAGE[0]);
    assert_eq!(
        build(&twice, &[]).expect_err("refused"),
        "Fix 1 is in the package twice."
    );
    assert_eq!(
        build(PACKAGE, &["Fix 9"]).expect_err("refused"),
        "Fix 9 is excluded but is not in the package."
    );
}
