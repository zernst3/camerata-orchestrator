//! The delta rescan's changed-file list from gitoxide, compared with the system git's on a
//! fixture repository built in the test (#587, the PO's ruling). The fixture covers added,
//! deleted, renamed, mode-only and binary changes, a change in a subfolder, a path with spaces,
//! and uncommitted work: a staged file, a staged rename, an unstaged edit, untracked files in a
//! new folder and an ignored file. It needs a system git to compare against: where none is
//! installed it says so and returns (it is never marked ignored).

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use super::rescan::{changed_paths, parse_name_status_z, parse_porcelain_z};

/// The system git in `dir`, with the test identity; raw stdout when it succeeds.
fn system(dir: &Path, args: &[&str]) -> Vec<u8> {
    let out = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=Acme Test",
            "-c",
            "user.email=acme@example.com",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn text(stdout: Vec<u8>) -> String {
    String::from_utf8(stdout).unwrap().trim().to_string()
}

/// What the old code asked the system git: the committed diff with rename detection, then the
/// uncommitted changes with every untracked file.
fn git_changed(dir: &Path, from: &str, to: &str) -> HashSet<String> {
    let mut paths = parse_name_status_z(&system(
        dir,
        &["diff", "--name-status", "-z", "-M", from, to],
    ));
    paths.extend(parse_porcelain_z(&system(
        dir,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    )));
    paths
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_changed_files_from_gitoxide_are_the_system_gits() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED the_changed_files_from_gitoxide_are_the_system_gits: it needs a system git \
             to compare against, and none is installed"
        );
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-app");
    std::fs::create_dir_all(&dir).unwrap();
    system(&dir, &["init", "-q"]);
    let long = "acme line that makes the file long enough to be found as a rename\n".repeat(20);
    write(&dir, "keep.txt", b"keep\n");
    write(&dir, "unchanged.txt", b"same\n");
    write(&dir, "delete-me.txt", b"gone soon\n");
    write(&dir, "rename-me.txt", long.as_bytes());
    write(&dir, "run.sh", b"echo acme\n");
    write(&dir, "logo.bin", &[0u8, 1, 2, 3, 255, 0, 7]);
    write(&dir, "src/deep/nested.rs", b"fn acme() {}\n");
    write(&dir, "docs/a file with spaces.md", b"# acme\n");
    write(&dir, ".gitignore", b"target/\n");
    system(&dir, &["add", "-A"]);
    system(&dir, &["commit", "-q", "-m", "inspected"]);
    let from = text(system(&dir, &["rev-parse", "HEAD"]));

    // Committed since the inspection.
    write(&dir, "added.txt", b"new\n");
    std::fs::remove_file(dir.join("delete-me.txt")).unwrap();
    system(&dir, &["add", "-A"]);
    system(&dir, &["mv", "rename-me.txt", "renamed.txt"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("run.sh"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
    }
    #[cfg(not(unix))]
    system(&dir, &["update-index", "--chmod=+x", "run.sh"]);
    write(&dir, "logo.bin", &[0u8, 9, 9, 9, 255, 0, 7]);
    write(&dir, "src/deep/nested.rs", b"fn acme() { 1 }\n");
    write(&dir, "docs/a file with spaces.md", b"# acme edited\n");
    write(&dir, "new folder/with space.txt", b"x\n");
    system(&dir, &["add", "-A"]);
    system(&dir, &["commit", "-q", "-m", "since"]);
    let to = text(system(&dir, &["rev-parse", "HEAD"]));

    // Not committed: staged, a staged rename, unstaged, untracked and ignored.
    write(&dir, "staged.txt", b"staged\n");
    system(&dir, &["add", "staged.txt"]);
    system(&dir, &["mv", "renamed.txt", "renamed-again.txt"]);
    write(&dir, "keep.txt", b"keep edited\n");
    write(&dir, "untracked/deep/u.txt", b"u\n");
    write(&dir, "untracked/v w.txt", b"v\n");
    write(&dir, "target/build.o", b"ignored\n");

    let expected = git_changed(&dir, &from, &to);
    // The fixture really has every case in it.
    for path in [
        "added.txt",
        "delete-me.txt",
        "rename-me.txt",
        "renamed.txt",
        "run.sh",
        "logo.bin",
        "src/deep/nested.rs",
        "docs/a file with spaces.md",
        "new folder/with space.txt",
        "staged.txt",
        "renamed-again.txt",
        "keep.txt",
        "untracked/deep/u.txt",
        "untracked/v w.txt",
    ] {
        assert!(expected.contains(path), "git names {path}: {expected:?}");
    }
    assert!(!expected.contains("unchanged.txt"));
    assert!(!expected.iter().any(|p| p.starts_with("target/")));

    let got = changed_paths(&dir, &from, &to).await;
    assert_eq!(got.as_ref().map(sorted), Ok(sorted(&expected)));
}

fn sorted(paths: &HashSet<String>) -> Vec<String> {
    let mut paths: Vec<String> = paths.iter().cloned().collect();
    paths.sort();
    paths
}

fn skipped_without_git(test: &str) -> bool {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED {test}: it needs a system git to build its fixture, and none is installed"
        );
        return true;
    }
    false
}

/// A repository `acme-app` with the repository `acme-lib` as a submodule at `libs/acme-lib`,
/// committed. Returns (app, lib, the app's commit).
fn app_with_a_submodule(root: &Path) -> (std::path::PathBuf, std::path::PathBuf, String) {
    let lib = root.join("acme-lib");
    std::fs::create_dir_all(&lib).unwrap();
    system(&lib, &["init", "-q"]);
    write(&lib, "src/lib.rs", b"pub fn acme() {}\n");
    system(&lib, &["add", "-A"]);
    system(&lib, &["commit", "-q", "-m", "lib one"]);
    let app = root.join("acme-app");
    std::fs::create_dir_all(&app).unwrap();
    system(&app, &["init", "-q"]);
    write(&app, "src/main.rs", b"fn main() {}\n");
    system(
        &app,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            &lib.to_string_lossy(),
            "libs/acme-lib",
        ],
    );
    system(&app, &["add", "-A"]);
    system(&app, &["commit", "-q", "-m", "with a submodule"]);
    let head = text(system(&app, &["rev-parse", "HEAD"]));
    (app, lib, head)
}

/// A moved submodule pointer names one folder path, while the reader reads every file under it:
/// the list cannot say which of those files changed, so it is an error (a full rescan).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_moved_submodule_pointer_is_an_error_never_a_folder_path() {
    if skipped_without_git("a_moved_submodule_pointer_is_an_error_never_a_folder_path") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, _lib, from) = app_with_a_submodule(tmp.path());
    let inner = app.join("libs/acme-lib");
    write(&inner, "src/lib.rs", b"pub fn acme() { 2 }\n");
    system(&inner, &["commit", "-q", "-am", "lib two"]);
    system(&app, &["add", "libs/acme-lib"]);
    system(&app, &["commit", "-q", "-m", "move the pointer"]);
    let to = text(system(&app, &["rev-parse", "HEAD"]));

    let got = changed_paths(&app, &from, &to).await;
    assert!(
        got.is_err(),
        "a moved submodule pointer gave a list: {got:?}"
    );
}

/// An edit inside a submodule's working tree is named by the status as the submodule's folder
/// only: an error (a full rescan), never that one path.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_edit_inside_a_submodule_is_an_error_never_a_folder_path() {
    if skipped_without_git("an_edit_inside_a_submodule_is_an_error_never_a_folder_path") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, _lib, head) = app_with_a_submodule(tmp.path());
    write(
        &app.join("libs/acme-lib"),
        "src/lib.rs",
        b"pub fn acme() { 3 }\n",
    );

    let got = changed_paths(&app, &head, &head).await;
    assert!(
        got.is_err(),
        "an edit inside a submodule gave a list: {got:?}"
    );
}

/// An untracked repository inside the working tree is one folder entry to the status, while the
/// reader reads the files in it: an error (a full rescan), never that one path.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_untracked_nested_repository_is_an_error_never_a_folder_path() {
    if skipped_without_git("an_untracked_nested_repository_is_an_error_never_a_folder_path") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let app = tmp.path().join("acme-app");
    std::fs::create_dir_all(&app).unwrap();
    system(&app, &["init", "-q"]);
    write(&app, "src/main.rs", b"fn main() {}\n");
    system(&app, &["add", "-A"]);
    system(&app, &["commit", "-q", "-m", "app"]);
    let head = text(system(&app, &["rev-parse", "HEAD"]));
    let nested = app.join("tools/acme-nested");
    std::fs::create_dir_all(&nested).unwrap();
    system(&nested, &["init", "-q"]);
    write(&nested, "run.py", b"print('acme')\n");

    let got = changed_paths(&app, &head, &head).await;
    assert!(
        got.is_err(),
        "an untracked nested repository gave a list: {got:?}"
    );
}

/// The repository's own settings can tell a status to look away from a submodule: `ignore` in
/// `.gitmodules` (`dirty` hides an edit inside it, `all` hides everything) or
/// `diff.ignoreSubmodules` in its config. The list must never follow them: an edit inside the
/// submodule is an error (a full rescan) whatever they say.
async fn an_edit_inside_a_submodule_is_an_error_whatever_the_repository_says(
    test: &str,
    hide: impl FnOnce(&Path),
) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, _lib, _) = app_with_a_submodule(tmp.path());
    hide(&app);
    system(&app, &["add", "-A"]);
    system(&app, &["commit", "-q", "--allow-empty", "-m", "settings"]);
    let head = text(system(&app, &["rev-parse", "HEAD"]));
    write(
        &app.join("libs/acme-lib"),
        "src/lib.rs",
        b"pub fn acme() { 4 }\n",
    );

    let got = changed_paths(&app, &head, &head).await;
    assert!(
        got.is_err(),
        "{test}: an edit inside a submodule the repository hides gave a list: {got:?}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_submodule_marked_ignore_dirty_is_still_an_error() {
    an_edit_inside_a_submodule_is_an_error_whatever_the_repository_says(
        "a_submodule_marked_ignore_dirty_is_still_an_error",
        |app| {
            system(
                app,
                &[
                    "config",
                    "-f",
                    ".gitmodules",
                    "submodule.libs/acme-lib.ignore",
                    "dirty",
                ],
            );
        },
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_submodule_marked_ignore_all_is_still_an_error() {
    an_edit_inside_a_submodule_is_an_error_whatever_the_repository_says(
        "a_submodule_marked_ignore_all_is_still_an_error",
        |app| {
            system(
                app,
                &[
                    "config",
                    "-f",
                    ".gitmodules",
                    "submodule.libs/acme-lib.ignore",
                    "all",
                ],
            );
        },
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_repository_set_to_ignore_submodules_is_still_an_error() {
    an_edit_inside_a_submodule_is_an_error_whatever_the_repository_says(
        "a_repository_set_to_ignore_submodules_is_still_an_error",
        |app| {
            system(app, &["config", "diff.ignoreSubmodules", "all"]);
        },
    )
    .await;
}

/// A submodule replaced by a plain file between the two commits: the old side was a submodule,
/// so the tree comparison refuses (its files cannot be listed).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_submodule_replaced_by_a_file_is_an_error() {
    if skipped_without_git("a_submodule_replaced_by_a_file_is_an_error") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, _lib, from) = app_with_a_submodule(tmp.path());
    system(&app, &["rm", "-q", "libs/acme-lib"]);
    write(&app, "libs/acme-lib", b"now a file\n");
    system(&app, &["add", "-A"]);
    system(&app, &["commit", "-q", "-m", "the submodule is a file now"]);
    let to = text(system(&app, &["rev-parse", "HEAD"]));

    let got = changed_paths(&app, &from, &to).await;
    assert!(
        got.is_err(),
        "a submodule replaced by a file gave a list: {got:?}"
    );
}

/// A submodule removed and the removal only staged: the index has no submodule left, and the
/// change shows only between HEAD's tree and the index. It is still an error.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_staged_submodule_removal_is_an_error() {
    if skipped_without_git("a_staged_submodule_removal_is_an_error") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, _lib, head) = app_with_a_submodule(tmp.path());
    system(&app, &["rm", "-q", "libs/acme-lib"]);

    let got = changed_paths(&app, &head, &head).await;
    assert!(
        got.is_err(),
        "a staged submodule removal gave a list: {got:?}"
    );
}

/// A pointer moved inside the submodule and staged, not committed: an error.
/// The index check refuses it first (the index holds a submodule); the HEAD-to-index arm is the backstop.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_staged_submodule_pointer_move_is_an_error() {
    if skipped_without_git("a_staged_submodule_pointer_move_is_an_error") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, _lib, head) = app_with_a_submodule(tmp.path());
    let inner = app.join("libs/acme-lib");
    write(&inner, "src/lib.rs", b"pub fn acme() { 5 }\n");
    system(&inner, &["commit", "-q", "-am", "lib five"]);
    system(&app, &["add", "libs/acme-lib"]);

    let got = changed_paths(&app, &head, &head).await;
    assert!(got.is_err(), "a staged pointer move gave a list: {got:?}");
}

/// A repository `acme-app` with `src/main.rs` and `src/other.rs` committed. Returns (dir, commit).
fn app_with_two_files(root: &Path) -> (std::path::PathBuf, String) {
    let app = root.join("acme-app");
    std::fs::create_dir_all(&app).unwrap();
    system(&app, &["init", "-q"]);
    write(&app, "src/main.rs", b"fn main() {}\n");
    write(&app, "src/other.rs", b"fn other() {}\n");
    system(&app, &["add", "-A"]);
    system(&app, &["commit", "-q", "-m", "app"]);
    let head = text(system(&app, &["rev-parse", "HEAD"]));
    (app, head)
}

/// The two index flags gix-status skips, as `git update-index` spells them.
const HIDDEN_FLAGS: [(&str, &str); 2] = [
    ("assume_unchanged", "--assume-unchanged"),
    ("skip_worktree", "--skip-worktree"),
];

/// #1131 for the delta rescan: git's status never reads a file flagged assume-unchanged or
/// skip-worktree, so an edit to one was invisible and the rescan kept its old findings. The
/// flagged file is now named as changed, so the scan reads it.
async fn an_edit_to_a_flagged_file_is_named(test: &str, flag: &str) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, head) = app_with_two_files(tmp.path());
    system(&app, &["update-index", flag, "src/main.rs"]);
    write(&app, "src/main.rs", b"fn main() { edited(); }\n");
    // git itself sees nothing: that is the blindness this guards.
    assert!(
        text(system(&app, &["status", "--porcelain"])).is_empty(),
        "git's status was expected to be blind to the {flag} edit"
    );

    let got = changed_paths(&app, &head, &head).await.unwrap();
    assert!(
        got.contains("src/main.rs"),
        "the {flag} edit was missed: {got:?}"
    );
    assert!(
        !got.contains("src/other.rs"),
        "an unflagged file was named: {got:?}"
    );
}

/// The twin: a flagged file that was not edited is named too (it is read again, which costs one
/// read and is never wrong), and the list is not an error.
async fn a_flagged_unchanged_file_is_read_again(test: &str, flag: &str) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let (app, head) = app_with_two_files(tmp.path());
    system(&app, &["update-index", flag, "src/main.rs"]);

    let got = changed_paths(&app, &head, &head).await.unwrap();
    let expected: HashSet<String> = ["src/main.rs".to_string()].into();
    assert_eq!(got, expected, "{flag}: only the flagged file is named");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_edit_to_an_assume_unchanged_file_is_named() {
    an_edit_to_a_flagged_file_is_named(
        "an_edit_to_an_assume_unchanged_file_is_named",
        HIDDEN_FLAGS[0].1,
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_edit_to_a_skip_worktree_file_is_named() {
    an_edit_to_a_flagged_file_is_named(
        "an_edit_to_a_skip_worktree_file_is_named",
        HIDDEN_FLAGS[1].1,
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unchanged_assume_unchanged_file_is_read_again() {
    a_flagged_unchanged_file_is_read_again(
        "an_unchanged_assume_unchanged_file_is_read_again",
        HIDDEN_FLAGS[0].1,
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unchanged_skip_worktree_file_is_read_again() {
    a_flagged_unchanged_file_is_read_again(
        "an_unchanged_skip_worktree_file_is_read_again",
        HIDDEN_FLAGS[1].1,
    )
    .await;
}
