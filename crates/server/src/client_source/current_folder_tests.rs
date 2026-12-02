//! A server started in a folder that is later removed must still link and read repositories
//! (#587). gitoxide reads the process's current folder on every open, so a removed current folder
//! once made every repository "not a git repository", where the system git never noticed.
//!
//! The current folder is process-wide, so the test runs again in a child process of its own that
//! removes its current folder, reads an absolute-path repository, and restores the folder.

use std::io::Write;
use std::path::Path;

use super::git;
use super::rescan::changed_paths;

const CHILD: &str = "CAMERATA_TEST_GONE_CWD_CHILD";

/// A repository with two commits (`a.txt` = "1", then "2") and an origin; returns both ids.
fn acme_repo(dir: &Path) -> (gix::ObjectId, gix::ObjectId) {
    let repo = gix::init(dir).unwrap();
    let mut ids = Vec::new();
    for i in 1..=2 {
        let a = repo.write_blob(format!("{i}\n")).unwrap().detach();
        let mut editor = repo.edit_tree(repo.empty_tree().id).unwrap();
        editor
            .upsert("a.txt", gix::objs::tree::EntryKind::Blob, a)
            .unwrap();
        let tree = editor.write().unwrap().detach();
        let (mut t1, mut t2) = (
            gix::date::parse::TimeBuf::default(),
            gix::date::parse::TimeBuf::default(),
        );
        let sig = gix::actor::Signature {
            name: "acme".into(),
            email: "acme@example.com".into(),
            time: gix::date::Time::new(1_700_000_000, 0),
        };
        let id = repo
            .commit_as(
                sig.to_ref(&mut t1),
                sig.to_ref(&mut t2),
                "refs/heads/main",
                format!("commit {i}"),
                tree,
                ids.last().copied(),
            )
            .unwrap()
            .detach();
        ids.push(id);
    }
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join(".git/config"))
        .unwrap();
    writeln!(
        config,
        "[remote \"origin\"]\n\turl = https://example.com/acme/portal.git"
    )
    .unwrap();
    (ids[0], ids[1])
}

#[tokio::test]
async fn a_repository_at_an_absolute_path_is_read_after_the_current_folder_is_removed() {
    if std::env::var_os(CHILD).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "client_source::current_folder_tests::a_repository_at_an_absolute_path_is_read_after_the_current_folder_is_removed",
                "--exact",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.contains("1 passed"),
            "the child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        return;
    }
    let root = tempfile::TempDir::new().unwrap();
    let repo_dir = root.path().join("clone").join("acme-portal");
    std::fs::create_dir_all(&repo_dir).unwrap();
    let (first, second) = acme_repo(&repo_dir);

    let original = std::env::current_dir().unwrap();
    let gone = root.path().join("gone");
    std::fs::create_dir(&gone).unwrap();
    std::env::set_current_dir(&gone).unwrap();
    std::fs::remove_dir(&gone).unwrap();
    assert!(
        std::env::current_dir().is_err(),
        "the current folder must be gone for this test to mean anything"
    );

    let origin = git::origin_url_blocking(&repo_dir);
    let changed = changed_paths(&repo_dir, &first.to_string(), &second.to_string()).await;
    let opened = git::open_trusted(&repo_dir).map(|_| ());

    std::env::set_current_dir(&original).unwrap();
    assert_eq!(opened, Ok(()));
    assert_eq!(
        origin,
        Ok(Some("https://example.com/acme/portal.git".to_string()))
    );
    assert_eq!(changed, Ok(["a.txt".to_string()].into_iter().collect()));
}

#[test]
fn a_relative_path_with_the_current_folder_gone_is_a_clear_error() {
    if std::env::var_os(CHILD).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "client_source::current_folder_tests::a_relative_path_with_the_current_folder_gone_is_a_clear_error",
                "--exact",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("1 passed"),
            "the child failed\nstdout:\n{stdout}"
        );
        return;
    }
    let root = tempfile::TempDir::new().unwrap();
    let original = std::env::current_dir().unwrap();
    let gone = root.path().join("gone");
    std::fs::create_dir(&gone).unwrap();
    std::env::set_current_dir(&gone).unwrap();
    std::fs::remove_dir(&gone).unwrap();
    let why = git::open_trusted(Path::new("acme-portal")).map(|_| ());
    std::env::set_current_dir(&original).unwrap();
    let why = why.unwrap_err();
    assert!(
        why.contains("relative") && why.contains("current folder"),
        "{why}"
    );
}
