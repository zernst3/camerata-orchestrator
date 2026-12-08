//! The worktree copy: what goes in, what stays out, and that links are never followed.

use super::*;
use std::fs;

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

#[test]
fn the_copy_holds_the_source_and_the_visibility_marker() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "package.json", "{}");
    write(src.path(), "src/a/b.ts", "export const b = 1;");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        fs::read_to_string(copy.path().join("src/a/b.ts")).unwrap(),
        "export const b = 1;"
    );
    assert!(copy.path().join("package.json").is_file());
    assert!(copy.path().join(COPY_MARKER).is_file());
    assert_ne!(copy.path(), src.path());
    assert_eq!(copy.files(), 2);
}

#[test]
fn build_output_installed_packages_and_git_stay_out() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "app.py", "print(1)");
    for skipped in SKIPPED_DIRS {
        write(src.path(), &format!("{skipped}/inner/file"), "host built");
        write(
            src.path(),
            &format!("pkg/{skipped}/inner/file"),
            "host built",
        );
    }
    let copy = copy_worktree(src.path()).unwrap();
    for skipped in SKIPPED_DIRS {
        assert!(!copy.path().join(skipped).exists(), "{skipped}");
        assert!(
            !copy.path().join("pkg").join(skipped).exists(),
            "pkg/{skipped}"
        );
    }
    assert!(copy.path().join("app.py").is_file());
}

#[test]
fn a_file_named_like_a_skipped_folder_is_copied() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "target", "a file, not the build folder");
    let copy = copy_worktree(src.path()).unwrap();
    assert!(copy.path().join("target").is_file());
}

#[cfg(unix)]
#[test]
fn a_link_is_copied_as_a_link_and_never_followed() {
    let src = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "id_ed25519", "host secret");
    std::os::unix::fs::symlink(outside.path().join("id_ed25519"), src.path().join("key")).unwrap();
    std::os::unix::fs::symlink(outside.path(), src.path().join("dir_link")).unwrap();
    let copy = copy_worktree(src.path()).unwrap();
    let key = copy.path().join("key");
    assert!(fs::symlink_metadata(&key).unwrap().file_type().is_symlink());
    assert!(fs::symlink_metadata(copy.path().join("dir_link"))
        .unwrap()
        .file_type()
        .is_symlink());
    // No byte of the file outside the worktree was copied in.
    for entry in walk(copy.path()) {
        if fs::symlink_metadata(&entry).unwrap().is_file() {
            assert_ne!(
                fs::read_to_string(&entry).unwrap(),
                "host secret",
                "{entry:?}"
            );
        }
    }
}

#[test]
fn the_copy_is_removed_when_dropped() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "a", "1");
    let copy = copy_worktree(src.path()).unwrap();
    let path = copy.path().to_path_buf();
    drop(copy);
    assert!(!path.exists());
}

#[test]
fn a_worktree_that_is_not_a_folder_is_refused() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "file", "1");
    assert!(copy_worktree(&src.path().join("file")).is_err());
    assert!(copy_worktree(&src.path().join("missing")).is_err());
}

#[tokio::test]
async fn the_async_copy_runs_off_the_runtime_threads() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "a", "1");
    let copy = copy_worktree_async(src.path().to_path_buf()).await.unwrap();
    assert!(copy.path().join("a").is_file());
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn secret_files_stay_out_of_the_copy() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "app.js", "1");
    for secret in [
        ".env",
        ".env.production",
        "config/.ENV.local",
        "certs/server.pem",
        "certs/server.key",
        "store.p12",
        "store.pfx",
        "id_rsa",
        "aws/credentials",
        "config/secrets.yml",
    ] {
        write(src.path(), secret, "TOKEN=value");
    }
    write(src.path(), "docs/README.env.md", "kept: not a secret name");
    let copy = copy_worktree(src.path()).unwrap();
    for secret in [
        ".env",
        ".env.production",
        "config/.ENV.local",
        "certs/server.pem",
        "certs/server.key",
        "store.p12",
        "store.pfx",
        "id_rsa",
        "aws/credentials",
        "config/secrets.yml",
    ] {
        assert!(!copy.path().join(secret).exists(), "{secret}");
    }
    assert!(copy.path().join("app.js").is_file());
    assert!(copy.path().join("docs/README.env.md").is_file());
    assert_eq!(copy.secret_files_left_out(), 10);
}

#[test]
fn a_git_file_of_a_linked_worktree_stays_out() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        ".git",
        "gitdir: /somewhere/main/.git/worktrees/x",
    );
    write(src.path(), "a", "1");
    let copy = copy_worktree(src.path()).unwrap();
    assert!(!copy.path().join(".git").exists());
}

#[tokio::test]
async fn closing_the_copy_removes_it_and_reports_success() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "deep/a/b/c", "1");
    let copy = copy_worktree(src.path()).unwrap();
    let path = copy.path().to_path_buf();
    copy.close_async().await.unwrap();
    assert!(!path.exists());
}
