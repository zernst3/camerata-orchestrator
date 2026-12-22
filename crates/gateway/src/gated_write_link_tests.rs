//! The real `gated_write` tool on a worktree whose repository carries links, and on protected
//! folder names in another letter case.

#![allow(clippy::unwrap_used)]

use std::os::unix::fs::symlink;

use super::*;

/// A worktree and a folder beside it, with the gateway's jail set to the worktree.
struct Place {
    worktree: std::path::PathBuf,
    beside: std::path::PathBuf,
    _env: camerata_test_env::EnvGuard,
    _dir: tempfile::TempDir,
}

fn place() -> Place {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let worktree = base.join("worktree");
    let beside = base.join("beside");
    std::fs::create_dir_all(worktree.join("src")).unwrap();
    std::fs::create_dir_all(&beside).unwrap();
    Place {
        _env: camerata_test_env::EnvGuard::set(WORKTREE_ROOT_ENV, &worktree),
        worktree,
        beside,
        _dir: dir,
    }
}

async fn write(path: &str) -> String {
    Gateway::with_rules(camerata_gateway::enforced_gate_rules())
        .gated_write(Parameters(WriteArgs {
            path: path.to_string(),
            content: "made-up content".to_string(),
        }))
        .await
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_link_to_a_file_that_does_not_exist_yet_is_refused() {
    let at = place();
    let outside = at.beside.join("created");
    symlink(&outside, at.worktree.join("notes.txt")).unwrap();
    symlink("notes.txt", at.worktree.join("second.txt")).unwrap();
    symlink(at.beside.join("no-folder"), at.worktree.join("docs")).unwrap();
    symlink("loop-b", at.worktree.join("loop-a")).unwrap();
    symlink("loop-a", at.worktree.join("loop-b")).unwrap();

    for path in [
        "notes.txt",
        "second.txt",
        "docs/a.txt",
        "loop-a",
        "loop-a/x.txt",
    ] {
        let out = write(path).await;
        assert!(out.starts_with("DENIED [JAIL"), "{path}: {out}");
    }
    assert!(!outside.exists(), "nothing is created outside the worktree");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_link_does_not_hide_a_protected_folder_from_the_path_rules() {
    let at = place();
    for (link, folder) in [("tools", ".camerata"), ("meta", ".git")] {
        std::fs::create_dir(at.worktree.join(folder)).unwrap();
        symlink(folder, at.worktree.join(link)).unwrap();

        let out = write(&format!("{link}/planted")).await;
        assert!(out.starts_with("DENIED [SEC-NO-"), "{folder}: {out}");
        assert!(!at.worktree.join(folder).join("planted").exists());
    }
}

/// A disk that ignores letter case (the default on macOS) opens `.git` for `.GIT`.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_protected_folder_is_protected_in_any_letter_case() {
    let at = place();
    for path in [
        ".Git/config",
        ".GIT/hooks/post-checkout",
        ".SSH/config",
        ".\u{17f}sh/config",
        ".Camerata/checks.toml",
        "sub/.CAMERATA/checks.toml",
    ] {
        let out = write(path).await;
        assert!(out.starts_with("DENIED [SEC-NO-"), "{path}: {out}");
        assert!(!at.worktree.join(path).exists());
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_link_that_stays_in_the_worktree_is_still_written_through() {
    let at = place();
    std::fs::write(at.worktree.join("src/lib.rs"), "old").unwrap();
    symlink("src", at.worktree.join("source")).unwrap();
    symlink("src/lib.rs", at.worktree.join("lib.rs")).unwrap();

    for path in ["source/new.rs", "lib.rs", "src/plain.rs"] {
        let out = write(path).await;
        assert!(out.starts_with("ALLOWED: wrote"), "{path}: {out}");
        assert_eq!(
            std::fs::read_to_string(at.worktree.join(path)).unwrap(),
            "made-up content"
        );
    }
}
