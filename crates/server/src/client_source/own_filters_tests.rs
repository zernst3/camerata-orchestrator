//! A folder whose own `.git/config` defines a filter command: reading it does not run the command.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use crate::test_git::DETERMINISTIC_GIT;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

struct Fixture {
    _dir: tempfile::TempDir,
    repo: PathBuf,
    ran: PathBuf,
}

/// A repository with one tracked file edited since the commit, whose configuration defines
/// filter `name` as a command that leaves a mark. The file keeps its size, so git has to read
/// (and filter) it to tell whether it changed.
fn fixture(name: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let ran = dir.path().join("ran");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(
        repo.join(".gitattributes"),
        format!("*.txt filter={name}\n"),
    )
    .unwrap();
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "one"]);
    for part in ["clean", "smudge"] {
        git(
            &repo,
            &[
                "config",
                &format!("filter.{name}.{part}"),
                &format!("touch '{}' && cat", ran.display()),
            ],
        );
    }
    git(
        &repo,
        &["config", &format!("filter.{name}.required"), "true"],
    );
    std::fs::write(repo.join("a.txt"), "two\n").unwrap();
    Fixture {
        _dir: dir,
        repo,
        ran,
    }
}

/// The fixture does what it claims: plain git runs the command on `status`.
#[test]
fn plain_git_runs_the_command_on_status() {
    let at = fixture("planted");
    git(&at.repo, &["status", "--porcelain"]);
    assert!(at.ran.exists());
}

#[tokio::test]
async fn reading_the_commit_stamp_does_not_run_it() {
    let at = fixture("planted");
    let (stamp, problems) = crate::onboard::capture_audited_ref("acme/app", &at.repo).await;
    assert!(!at.ran.exists(), "the repository's command ran");
    assert!(stamp.dirty, "the edit is still seen");
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn an_opened_repository_has_no_driver_of_its_own() {
    let at = fixture("planted");
    let repo = super::git::open_trusted(&at.repo).unwrap();
    let left = repo.config_snapshot().string("filter.planted.clean");
    assert_eq!(left, None);
    let changed = repo
        .status(gix::progress::Discard)
        .unwrap()
        .into_iter(None)
        .unwrap()
        .count();
    assert_eq!(changed, 1);
    assert!(!at.ran.exists(), "the repository's command ran");
}

/// The system git Camerata starts in the folder leaves it out too, whatever the name holds.
#[tokio::test]
async fn the_system_git_camerata_starts_does_not_run_it() {
    for name in ["planted", "a=b.c"] {
        let at = fixture(name);
        let out = crate::workspace::git(Some(&at.repo), &["status", "--porcelain"])
            .await
            .unwrap();
        assert!(out.status.success(), "{name}: {out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), " M a.txt\n", "{name}");
        assert!(!at.ran.exists(), "{name}: the repository's command ran");
    }
}

/// Git starts what the folder's hooks and configuration name, so it is handed no credential.
#[test]
fn git_is_started_without_a_credential() {
    let cmd =
        crate::workspace::git_command(Some(Path::new(".")), crate::workspace::GitEnv::Network);
    for name in [
        "ANTHROPIC_API_KEY",
        "OPENROUTER_API_KEY",
        "CAMERATA_GITHUB_TOKEN",
    ] {
        let removed = cmd
            .as_std()
            .get_envs()
            .any(|(k, v)| k == name && v.is_none());
        assert!(removed, "git is handed {name}");
    }
}
