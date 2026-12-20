//! The delta rescan reads a tracked file the clone marks assume-unchanged or skip-worktree
//! (#1154). The scan reads the working tree, but gitoxide's status never looks at an index entry
//! carrying either flag, so an edit to such a file was never named and the rescan kept its old
//! findings. The fixtures here are real repositories built in a temp folder.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::rescan::changed_paths;
use crate::test_git::git;

fn have_git() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A committed repository `acme-app` with a few files. Returns (folder, HEAD).
fn app(root: &Path) -> (PathBuf, String) {
    let dir = root.join("acme-app");
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"]);
    write(&dir, "src/hidden.rs", b"fn acme() {}\n");
    write(&dir, "src/plain.rs", b"fn plain() {}\n");
    write(&dir, "src/other.rs", b"fn other() {}\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "inspected"]);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    (dir, head)
}

fn sorted(paths: &HashSet<String>) -> Vec<String> {
    let mut paths: Vec<String> = paths.iter().cloned().collect();
    paths.sort();
    paths
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_edit_to_an_assume_unchanged_file_is_named() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, head) = app(tmp.path());
    git(
        &dir,
        &["update-index", "--assume-unchanged", "src/hidden.rs"],
    );
    write(&dir, "src/hidden.rs", b"fn acme() { 1 }\n");
    // Git itself no longer shows the edit: that is the hiding.
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");

    let got = changed_paths(&dir, &head, &head).await.map(|p| sorted(&p));
    assert_eq!(got, Ok(vec!["src/hidden.rs".to_string()]));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_edit_to_a_skip_worktree_file_is_named() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, head) = app(tmp.path());
    git(&dir, &["update-index", "--skip-worktree", "src/hidden.rs"]);
    write(&dir, "src/hidden.rs", b"fn acme() { 2 }\n");
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");

    let got = changed_paths(&dir, &head, &head).await.map(|p| sorted(&p));
    assert_eq!(got, Ok(vec!["src/hidden.rs".to_string()]));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_flagged_file_deleted_from_the_folder_is_named() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, head) = app(tmp.path());
    git(
        &dir,
        &["update-index", "--assume-unchanged", "src/hidden.rs"],
    );
    std::fs::remove_file(dir.join("src/hidden.rs")).unwrap();

    let got = changed_paths(&dir, &head, &head).await.map(|p| sorted(&p));
    assert_eq!(got, Ok(vec!["src/hidden.rs".to_string()]));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_skip_worktree_file_deleted_from_the_folder_is_named() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, head) = app(tmp.path());
    git(&dir, &["update-index", "--skip-worktree", "src/hidden.rs"]);
    std::fs::remove_file(dir.join("src/hidden.rs")).unwrap();

    let got = changed_paths(&dir, &head, &head).await.map(|p| sorted(&p));
    assert_eq!(got, Ok(vec!["src/hidden.rs".to_string()]));
}

/// A skip-worktree file nobody edited is read again (named), and an unmarked untouched file is
/// not.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_skip_worktree_file_nobody_edited_is_read_again() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, head) = app(tmp.path());
    git(&dir, &["update-index", "--skip-worktree", "src/hidden.rs"]);

    let got = changed_paths(&dir, &head, &head).await.map(|p| sorted(&p));
    assert_eq!(got, Ok(vec!["src/hidden.rs".to_string()]));
}

/// The twin: an edit to an unmarked file is named as before, and a flagged file nobody edited is
/// read again (named) rather than skipped, while an unmarked untouched file is not named.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unmarked_edit_is_named_and_a_flagged_unchanged_file_is_read_again() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, head) = app(tmp.path());
    git(
        &dir,
        &["update-index", "--assume-unchanged", "src/hidden.rs"],
    );
    write(&dir, "src/plain.rs", b"fn plain() { 3 }\n");

    let got = changed_paths(&dir, &head, &head).await.map(|p| sorted(&p));
    assert_eq!(
        got,
        Ok(vec![
            "src/hidden.rs".to_string(),
            "src/plain.rs".to_string()
        ])
    );
}

/// The twin with no flag anywhere: nothing is named for a clean tree.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_clean_tree_with_no_flag_names_nothing() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, head) = app(tmp.path());

    let got = changed_paths(&dir, &head, &head).await.map(|p| sorted(&p));
    assert_eq!(got, Ok(Vec::<String>::new()));
}

/// A real sparse checkout (cone mode, with a sparse index) stores a folder outside the cone as
/// one skip-worktree entry. The files under it cannot be listed one by one, so the delta is
/// refused and the repository is scanned in full: it never comes back clean over a changed file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_sparse_folder_in_the_index_refuses_the_delta() {
    if !have_git() {
        eprintln!("SKIPPED: it needs a system git to build its fixture");
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (dir, _) = app(tmp.path());
    write(&dir, "docs/guide.md", b"# guide\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "docs"]);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    git(
        &dir,
        &["sparse-checkout", "init", "--cone", "--sparse-index"],
    );
    git(&dir, &["sparse-checkout", "set", "src"]);
    write(&dir, "src/plain.rs", b"fn plain() { 4 }\n");

    let got = changed_paths(&dir, &head, &head).await;
    let why = got.expect_err("a sparse folder cannot be listed file by file");
    assert!(why.contains("sparse folder docs/"), "{why}");
}
