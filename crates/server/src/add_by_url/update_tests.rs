//! The update of an existing clone (#1197) on a machine where git has no identity: no
//! `user.name`, no `user.email`, no system or user configuration at all. Moving a remote branch
//! writes a reflog entry, and an entry needs a committer, so an update that does not bring its
//! own fallback fails on every such machine (found in CI, where no identity is configured).

use std::sync::atomic::AtomicBool;

use super::super::address::GithubRepo;
use super::super::clone::{clone_repo, CloneJob};
use super::super::progress::CloneProgress;
use super::super::test_remote::{Access, TestRemote};
use super::fetch_with;

#[tokio::test]
async fn an_update_works_on_a_machine_with_no_git_identity_and_writes_none_to_the_config() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &[("README.md", "# Portal\n")]);
    let parent = tempfile::tempdir().unwrap();
    let cloned = clone_repo(
        CloneJob {
            repo: GithubRepo {
                owner: "acme".to_string(),
                name: "portal".to_string(),
            },
            remote_url: remote.url("acme", "portal"),
            token: None,
            parent: parent.path().to_path_buf(),
            create_parent: false,
            keep_parent: false,
        },
        CloneProgress::new(),
    )
    .await
    .expect("the clone works");
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");
    let config_before = std::fs::read_to_string(cloned.path.join(".git/config")).unwrap();

    let (dir, url) = (cloned.path.clone(), remote.url("acme", "portal"));
    let outcome = tokio::task::spawn_blocking(move || {
        fetch_with(
            &dir,
            &url,
            None,
            &AtomicBool::new(false),
            // No user, system or environment configuration: no identity can come from anywhere.
            gix::open::Options::isolated(),
        )
    })
    .await
    .unwrap();

    outcome.expect("an update needs no git identity of the machine");
    let moved = gix::open(&cloned.path)
        .unwrap()
        .find_reference("refs/remotes/origin/main")
        .unwrap()
        .id()
        .to_string();
    let served = gix::open(&cloned.path)
        .unwrap()
        .head_id()
        .unwrap()
        .to_string();
    assert_ne!(
        moved, served,
        "the remote branch did not move to the new commit"
    );
    assert_eq!(
        std::fs::read_to_string(cloned.path.join(".git/config")).unwrap(),
        config_before,
        "the fallback identity was written to .git/config"
    );
}
