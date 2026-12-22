//! Building each app folder into a git repository of its own.

use std::path::Path;

use super::build::build_apps;
use super::tests_key::app;

fn tracked(repo: &Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(repo)
        .args(["ls-files"])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn head(repo: &Path) -> String {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
async fn every_app_becomes_its_own_repository_with_every_file_and_nothing_else() {
    let src = tempfile::tempdir().unwrap();
    app(
        src.path(),
        "acme-b",
        &[("src/x.ts", "x\n"), ("package.json", "{}\n")],
    );
    app(src.path(), "acme-a", &[("main.py", "y\n")]);
    std::fs::write(src.path().join("stray.txt"), "not an app").unwrap();
    let into = tempfile::tempdir().unwrap();
    let built = build_apps(src.path(), into.path()).await.expect("builds");
    let names: Vec<_> = built.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["acme-a", "acme-b"]);
    assert_eq!(built[1].1, into.path().join("acme-b"));
    assert_eq!(tracked(&built[1].1), ["package.json", "src/x.ts"]);
    assert_eq!(tracked(&built[0].1), ["main.py"]);
    assert!(!into.path().join("stray.txt").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_in_an_app_is_refused() {
    let src = tempfile::tempdir().unwrap();
    app(src.path(), "acme-a", &[("main.py", "y\n")]);
    std::os::unix::fs::symlink("/etc/hostname", src.path().join("acme-a/link")).unwrap();
    let into = tempfile::tempdir().unwrap();
    let err = build_apps(src.path(), into.path()).await.unwrap_err();
    assert!(err.to_string().contains("link"), "{err}");
}

#[tokio::test]
async fn two_builds_hold_the_same_commit() {
    let src = tempfile::tempdir().unwrap();
    app(src.path(), "acme-a", &[("main.py", "y\n")]);
    let one = tempfile::tempdir().unwrap();
    let two = tempfile::tempdir().unwrap();
    let a = build_apps(src.path(), one.path()).await.unwrap();
    let b = build_apps(src.path(), two.path()).await.unwrap();
    assert_eq!(head(&a[0].1), head(&b[0].1));
}

#[tokio::test]
async fn a_folder_that_is_already_there_is_refused_and_left_alone() {
    let src = tempfile::tempdir().unwrap();
    app(src.path(), "acme-a", &[("main.py", "y\n")]);
    let into = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(into.path().join("acme-a")).unwrap();
    std::fs::write(into.path().join("acme-a/keep.txt"), "mine").unwrap();
    let err = build_apps(src.path(), into.path()).await.unwrap_err();
    assert!(err.to_string().contains("acme-a"), "{err}");
    assert_eq!(
        std::fs::read_to_string(into.path().join("acme-a/keep.txt")).unwrap(),
        "mine"
    );
}

#[tokio::test]
async fn a_source_with_no_app_is_refused() {
    let src = tempfile::tempdir().unwrap();
    let into = tempfile::tempdir().unwrap();
    assert!(build_apps(src.path(), into.path()).await.is_err());
    assert!(build_apps(&src.path().join("missing"), into.path())
        .await
        .is_err());
}

#[tokio::test]
async fn the_commits_a_build_makes_are_known_without_keeping_the_build() {
    let src = tempfile::tempdir().unwrap();
    app(src.path(), "acme-a", &[("main.py", "y\n")]);
    app(src.path(), "acme-b", &[("main.py", "z\n")]);
    let into = tempfile::tempdir().unwrap();
    let built = build_apps(src.path(), into.path()).await.unwrap();
    let commits = super::build::built_commits(src.path()).await.unwrap();
    assert_eq!(commits.len(), 2);
    for (name, folder) in &built {
        assert_eq!(commits[name], head(folder), "{name}");
    }
    // A changed app builds to another commit.
    app(src.path(), "acme-a", &[("main.py", "changed\n")]);
    let again = super::build::built_commits(src.path()).await.unwrap();
    assert_ne!(again["acme-a"], commits["acme-a"]);
    assert_eq!(again["acme-b"], commits["acme-b"]);
}
