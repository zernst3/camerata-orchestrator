//! "Clone / update all repos" on a repository that is already linked or cloned goes through
//! `workspace::refresh_resolved`, not `clone_or_pull`. It must keep the token off every command
//! line too (#1197): the update runs in this process like the gate clone's, and a failed update
//! says so instead of reporting the clone as current. The token in every test is made up when the
//! test runs, and the searches are the ones of the parent module.

use super::*;
use crate::workspace::refresh_resolved;

/// Send every https address that is not the plain one of the test repository to a closed port on
/// this machine, so a step that built its own address (one with the token in it) can reach no
/// real host. The plain address still reaches the test remote: git takes the longest matching
/// rewrite and the in-process redirect takes the first one added.
/// Both rewrites end when the guards drop.
fn nothing_else_leaves(
    remote: &TestRemote,
) -> (test_seams::RewriteGuard, test_seams::RewriteGuard) {
    let plain = github_is(remote);
    let everything_else = test_seams::rewrite_remote("https://", "http://127.0.0.1:9/");
    (plain, everything_else)
}

/// A linked clone of the test repository under `root`, made by the gate clone.
async fn linked_clone(root: &Path, secret: &str) -> std::path::PathBuf {
    let first = clone_or_pull(root, REPO, secret).await;
    assert!(first.cloned, "the setup clone failed: {}", first.detail);
    root.join(REPO)
}

#[tokio::test]
async fn refreshing_a_linked_clone_keeps_the_token_off_every_command_line_and_updates_it() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = nothing_else_leaves(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();
    let clone = linked_clone(root.path(), &secret).await;

    remote.add_commit("acme", "portal", "CHANGELOG.md", "# Changes\n");
    let before = remote.requests().len();
    let refreshed = refresh_resolved(&clone, REPO, &secret).await;

    // The command lines first: they hold the token whether or not the update worked.
    assert_token_nowhere("after the refresh", &secret, root.path(), &refreshed);
    assert_token_only_in_authorization("after the refresh", &secret, &remote, &logs.text());
    assert!(refreshed.cloned, "{}", refreshed.detail);
    assert_eq!(
        refreshed.branch.as_deref(),
        Some("main"),
        "{}",
        refreshed.detail
    );
    assert_eq!(refreshed.detail, "on main · clean");
    assert_eq!(
        std::fs::read_to_string(clone.join("CHANGELOG.md"))
            .ok()
            .as_deref(),
        Some("# Changes\n"),
        "the refresh did not bring the new commit: {}",
        logs.text()
    );
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{secret}"))
    );
    assert!(
        remote.requests()[before..]
            .iter()
            .any(|r| r.authorization.as_deref() == Some(expected.as_str())),
        "the refresh never offered the token to the remote"
    );
}

#[tokio::test]
async fn a_refresh_that_fails_says_not_updated_and_the_token_is_nowhere() {
    let secret = made_up_token();
    let wrong = made_up_token();
    let (logs, _guard) = capture_logs();

    // Refused credentials: the token offered is the wrong one, the remote answers 401.
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let github = nothing_else_leaves(&remote);
    let root = tempfile::tempdir().unwrap();
    let clone = linked_clone(root.path(), &secret).await;
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");
    let refused = refresh_resolved(&clone, REPO, &wrong).await;
    assert_token_nowhere("refused on refresh", &wrong, root.path(), &refused);
    assert_token_only_in_authorization("refused on refresh", &wrong, &remote, &logs.text());
    assert!(refused.cloned, "{refused:?}");
    assert!(refused.detail.contains("not updated"), "{}", refused.detail);
    assert!(!refused.detail.contains("clean"), "{}", refused.detail);
    assert!(
        !clone.join("NEXT.md").exists(),
        "a refresh with a refused token still changed the clone"
    );
    drop(github);

    // An unreachable host.
    let mut gone = remote_with_portal(Access::Token(secret.clone()));
    let _github = nothing_else_leaves(&gone);
    let root_gone = tempfile::tempdir().unwrap();
    let clone_gone = linked_clone(root_gone.path(), &secret).await;
    gone.stop();
    let unreachable = refresh_resolved(&clone_gone, REPO, &secret).await;
    assert_token_nowhere(
        "unreachable on refresh",
        &secret,
        root_gone.path(),
        &unreachable,
    );
    assert!(
        unreachable.detail.contains("not updated"),
        "{}",
        unreachable.detail
    );
    assert!(
        !unreachable.detail.contains("clean"),
        "{}",
        unreachable.detail
    );

    // Nothing above reached the log with a token in it.
    for secret in [&secret, &wrong] {
        let token = Token::new(secret).unwrap();
        assert!(
            !contains_token(logs.text().as_bytes(), &token),
            "a token is in the log: {}",
            logs.text()
        );
    }
}

/// A linked folder brings its own git settings. They do not decide where the update goes.
#[tokio::test]
async fn a_linked_folders_own_git_settings_do_not_send_the_update_elsewhere() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = nothing_else_leaves(&remote);
    let root = tempfile::tempdir().unwrap();
    let clone = linked_clone(root.path(), &secret).await;
    let other = remote_with_portal(Access::Token(made_up_token()));
    let aimed_at = format!("url.{}.insteadOf", other.url("acme", "portal"));
    crate::test_git::git(
        &clone,
        &["config", &aimed_at, &remote.url("acme", "portal")],
    );
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");

    let refreshed = refresh_resolved(&clone, REPO, &secret).await;

    assert_eq!(other.requests().len(), 0, "{}", refreshed.detail);
    assert_eq!(refreshed.detail, "on main · clean");
    assert!(clone.join("NEXT.md").exists());
}

/// The update moves the branch forward and starts no program the folder brings.
#[cfg(unix)]
#[tokio::test]
async fn an_update_runs_no_hook_of_the_linked_folder() {
    use std::os::unix::fs::PermissionsExt;
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = nothing_else_leaves(&remote);
    let root = tempfile::tempdir().unwrap();
    let clone = linked_clone(root.path(), &secret).await;
    let hook = clone.join(".git/hooks/post-merge");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\ntouch ran-the-hook\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");

    let refreshed = refresh_resolved(&clone, REPO, &secret).await;

    assert!(clone.join("NEXT.md").exists(), "{}", refreshed.detail);
    assert!(!clone.join("ran-the-hook").exists(), "the hook ran");
}
