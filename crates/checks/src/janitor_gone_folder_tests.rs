//! The janitor's git reads when the process's current folder has been removed (#587): gitoxide
//! reads that folder on every open, so each read once failed as "not inside a git repository".
//! The current folder is process-wide, so each test runs again in a child process of its own.

use super::*;

const CHILD: &str = "CAMERATA_TEST_GONE_CWD_CHILD";

/// In the parent: run `name` again in a child and require that it passed. `true` in the parent.
fn delegated_to_child(name: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "the child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    true
}

/// A repository holding an ignored file, and the process's current folder removed.
fn repo_with_the_current_folder_gone() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::TempDir::new().unwrap();
    let repo_dir = root.path().join("acme-portal");
    std::fs::create_dir_all(&repo_dir).unwrap();
    gix::init(&repo_dir).unwrap();
    std::fs::write(repo_dir.join(".gitignore"), "ignored.txt\n").unwrap();
    std::fs::write(repo_dir.join("ignored.txt"), "x").unwrap();
    let original = std::env::current_dir().unwrap();
    let gone = root.path().join("gone");
    std::fs::create_dir(&gone).unwrap();
    std::env::set_current_dir(&gone).unwrap();
    std::fs::remove_dir(&gone).unwrap();
    assert!(std::env::current_dir().is_err());
    (root, repo_dir, original)
}

#[test]
fn the_ignore_read_works_after_the_current_folder_is_removed() {
    if delegated_to_child(
        "janitor::gone_folder_tests::the_ignore_read_works_after_the_current_folder_is_removed",
    ) {
        return;
    }
    let (_root, repo_dir, original) = repo_with_the_current_folder_gone();
    let status = check_gitignore_status(&repo_dir.join("ignored.txt"));
    std::env::set_current_dir(original).unwrap();
    assert!(matches!(status, GitIgnoreStatus::Ignored), "{status:?}");
}

#[test]
fn the_worktree_list_is_read_after_the_current_folder_is_removed() {
    if delegated_to_child(
        "janitor::gone_folder_tests::the_worktree_list_is_read_after_the_current_folder_is_removed",
    ) {
        return;
    }
    let (_root, repo_dir, original) = repo_with_the_current_folder_gone();
    let listed = registered_worktree_paths(&repo_dir);
    std::env::set_current_dir(original).unwrap();
    assert!(listed.is_some_and(|paths| !paths.is_empty()));
}
