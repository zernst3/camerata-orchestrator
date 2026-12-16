//! #1226: the git the product starts to commit or fetch runs git's automatic maintenance in the
//! foreground, so no process outlives the command and races a later folder removal.
//!
//! Since git 2.47 a commit's automatic maintenance runs detached: `git maintenance run --auto
//! --detach` takes `.git/objects/maintenance.lock` a moment after the commit has returned. A
//! folder removed right after the commit can meet that lock being made or removed and fail with
//! "Directory not empty". The product passes `-c maintenance.autoDetach=false` per command (no
//! setting is written to a user's configuration), and the user's repository still gets its
//! maintenance: it runs before git returns.
//!
//! In an integration test (its own process) so the trace variable cannot disturb any other test.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use camerata_server::onboard::scaffold_greenfield_blocking;
use camerata_server::workspace::{
    commit_all, git_command, init_repo_with_initial_commit, GitEnv, GIT_FOREGROUND_MAINTENANCE,
};
use camerata_test_env::EnvGuard;

/// Runs of the removal loops. The loop is a regression guard that did not reproduce the race on
/// CI; the proof rests on the trace assert, the argument check and the source scan.
const RUNS: usize = 120;

/// `(major, minor)` of the git on this machine.
fn git_version() -> (u32, u32) {
    let out = camerata_test_env::offline_command("git")
        .arg("--version")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut nums = text
        .split_whitespace()
        .nth(2)
        .unwrap_or("0.0")
        .split('.')
        .map(|n| n.parse::<u32>().unwrap_or(0));
    (nums.next().unwrap_or(0), nums.next().unwrap_or(0))
}

fn has_detached_maintenance(git: (u32, u32)) -> bool {
    git >= (2, 47)
}

/// The trace lines that start a detached maintenance run.
fn detached_runs(trace: &str) -> Vec<String> {
    trace
        .lines()
        .filter(|l| l.contains("maintenance run") && l.contains("--detach"))
        .filter(|l| !l.contains("--no-detach"))
        .map(str::to_string)
        .collect()
}

fn args_of(cmd: &tokio::process::Command) -> Vec<String> {
    cmd.as_std()
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn every_command_the_shared_builder_makes_carries_the_foreground_setting() {
    for mode in [GitEnv::Network, GitEnv::Isolated] {
        let args = args_of(&git_command(None, mode));
        assert!(
            args.windows(2)
                .any(|w| w == ["-c", "maintenance.autoDetach=false"]),
            "{mode:?}: the command line lacks `-c maintenance.autoDetach=false`: {args:?}"
        );
    }
    assert_eq!(
        GIT_FOREGROUND_MAINTENANCE,
        ["-c", "maintenance.autoDetach=false"]
    );
}

/// Product source files (no tests): `crates/*/src/**/*.rs` cut at their first `#[cfg(test)]`.
fn product_sources() -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            walk(&src, &mut files);
        }
    }
    let mut out = Vec::new();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let in_tests_dir = path
            .components()
            .any(|c| c.as_os_str() == "tests" || c.as_os_str() == "test_support");
        let test_named = name.ends_with("_test.rs")
            || name.ends_with("_tests.rs")
            || name.starts_with("tests_")
            || name.starts_with("test_")
            || name == "tests.rs"
            || name == "test.rs";
        if in_tests_dir || test_named {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let product = text
            .split("#[cfg(test)]")
            .next()
            .unwrap_or_default()
            .to_string();
        out.push((path, product));
    }
    out
}

/// A new call site cannot forget the setting: product code starts `git` in exactly one file,
/// `workspace.rs`, whose two builders carry it. Every other product spawn of `git` fails here.
#[test]
fn product_code_starts_git_only_through_the_shared_builders() {
    let mut strays = Vec::new();
    for (path, product) in product_sources() {
        if path.ends_with("server/src/workspace.rs") {
            continue;
        }
        for (i, line) in product.lines().enumerate() {
            if line.contains("Command::new(\"git\")") || line.contains("offline_command(\"git\")") {
                strays.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(
        strays.is_empty(),
        "product code starts git outside the shared builders in workspace.rs \
         (`git_command` and `git_blocking_command`, both built on `git_program`), so it may start a detached maintenance run:\n{}",
        strays.join("\n")
    );
}

/// The trace of every git started while `f` runs (the product's own commit commands and the
/// maintenance runs they start).
fn traced<F: FnOnce()>(f: F) -> String {
    let tmp = tempfile::TempDir::new().unwrap();
    let file = tmp.path().join("trace.log");
    {
        let _trace = EnvGuard::set("GIT_TRACE", &file);
        f();
    }
    std::fs::read_to_string(&file).unwrap_or_default()
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

#[test]
#[serial_test::serial(process_env)]
fn a_workspace_commit_starts_no_detached_maintenance_run() {
    let version = git_version();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let repo = tempfile::TempDir::new().unwrap();
    let trace = traced(|| {
        rt.block_on(async {
            write(repo.path(), "a.txt", "one\n");
            init_repo_with_initial_commit(repo.path(), "first")
                .await
                .unwrap();
            write(repo.path(), "a.txt", "two\n");
            commit_all(repo.path(), "second").await.unwrap();
        });
    });
    let detached = detached_runs(&trace);
    assert!(
        detached.is_empty(),
        "git {}.{}: the product's commit started a detached maintenance run:\n{}",
        version.0,
        version.1,
        detached.join("\n")
    );
    if has_detached_maintenance(version) {
        assert!(
            trace.contains("maintenance run"),
            "git {}.{} starts maintenance after a commit; the trace shows none, so this test \
             watches nothing:\n{trace}",
            version.0,
            version.1
        );
    }
}

#[test]
#[serial_test::serial(process_env)]
fn the_greenfield_scaffold_starts_no_detached_maintenance_run() {
    let version = git_version();
    let tmp = tempfile::TempDir::new().unwrap();
    let dest = tmp.path().join("fresh");
    let trace = traced(|| {
        scaffold_greenfield_blocking(&dest, &[], &[], "acme/fresh").unwrap();
    });
    let detached = detached_runs(&trace);
    assert!(
        detached.is_empty(),
        "git {}.{}: the greenfield commit started a detached maintenance run:\n{}",
        version.0,
        version.1,
        detached.join("\n")
    );
    if has_detached_maintenance(version) {
        assert!(
            trace.contains("maintenance run"),
            "git {}.{} starts maintenance after a commit; the trace shows none, so this test \
             watches nothing:\n{trace}",
            version.0,
            version.1
        );
    }
}

/// A folder removed right after the product's commit. The loop is a regression guard that did
/// not reproduce the race on CI; the proof rests on the trace assert, the argument check and the
/// source scan.
#[test]
#[serial_test::serial(process_env)]
fn a_folder_removed_right_after_the_products_commit_is_removed() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = tempfile::TempDir::new().unwrap();
    for i in 0..RUNS {
        let repo = base.path().join(format!("repo-{i}"));
        std::fs::create_dir_all(&repo).unwrap();
        write(&repo, "a.txt", "one\n");
        rt.block_on(init_repo_with_initial_commit(&repo, "first"))
            .unwrap();
        std::fs::remove_dir_all(&repo)
            .unwrap_or_else(|e| panic!("run {i}: removing {} failed: {e}", repo.display()));
    }
    for i in 0..RUNS {
        let dest = base.path().join(format!("green-{i}"));
        scaffold_greenfield_blocking(&dest, &[], &[], "acme/fresh").unwrap();
        std::fs::remove_dir_all(&dest)
            .unwrap_or_else(|e| panic!("run {i}: removing {} failed: {e}", dest.display()));
    }
}
