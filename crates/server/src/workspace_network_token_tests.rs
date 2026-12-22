//! The rest of the network steps hand the token to git the same way (#1263): the pull and the
//! fetch of one branch, the pushes and the re-fetch. The token is on no command line, in no
//! address and in no file, and a folder's own git configuration does not decide who gets it. The
//! token in every test is made up when the test runs, and the searches are the ones of the parent
//! module.

use super::*;
use crate::project::ProjectStore;
use crate::workspace::{apply_local, fetch_branch, pull_branch, push_branch};

/// A clone of the test repository under a scratch folder, its remote and what was logged.
struct Linked {
    secret: String,
    remote: TestRemote,
    _github: (test_seams::RewriteGuard, test_seams::RewriteGuard),
    root: tempfile::TempDir,
    logs: LogBuf,
    _logging: tracing::subscriber::DefaultGuard,
}

impl Linked {
    async fn new() -> Self {
        let secret = made_up_token();
        let remote = remote_with_portal(Access::Token(secret.clone()));
        let github = refresh::nothing_else_leaves(&remote);
        let root = tempfile::tempdir().unwrap();
        let (logs, logging) = capture_logs();
        refresh::linked_clone(root.path(), &secret).await;
        // The governance commit is made as the operator, who has a name here.
        let clone = root.path().join(REPO);
        crate::test_git::git(&clone, &["config", "user.name", "Test"]);
        crate::test_git::git(&clone, &["config", "user.email", "t@example.com"]);
        Self {
            secret,
            remote,
            _github: github,
            root,
            logs,
            _logging: logging,
        }
    }

    fn clone(&self) -> std::path::PathBuf {
        self.root.path().join(REPO)
    }

    /// A commit on a new local branch, for a push.
    fn commit_on(&self, branch: &str) -> String {
        let clone = self.clone();
        crate::test_git::git(&clone, &["checkout", "-q", "-b", branch]);
        std::fs::write(clone.join("WORK.md"), "work\n").unwrap();
        crate::test_git::git(&clone, &["add", "WORK.md"]);
        crate::test_git::git(&clone, &["commit", "-q", "-m", "work"]);
        crate::test_git::git(&clone, &["rev-parse", "HEAD"])
    }

    fn head_on_remote(&self, branch: &str) -> String {
        let bare = self.remote.repo_dir("acme", "portal");
        crate::test_git::git(&bare, &["rev-parse", &format!("refs/heads/{branch}")])
    }

    /// The token is nowhere a person or a program could read it, and the remote was offered it.
    fn assert_only_offered(&self, label: &str, returned: &str) {
        let out = RepoCheckout {
            repo: REPO.to_string(),
            cloned: true,
            path: String::new(),
            branch: None,
            dirty: false,
            detail: returned.to_string(),
        };
        assert_token_nowhere(label, &self.secret, self.root.path(), &out);
        assert_token_only_in_authorization(label, &self.secret, &self.remote, &self.logs.text());
    }
}

/// The projects a push is allowed for: one of the operator's own lists the repository.
fn own_project() -> ProjectStore {
    let projects = ProjectStore::new();
    let project = projects
        .create("Acme tools", vec![REPO.to_string()])
        .unwrap();
    projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    projects
}

#[tokio::test]
async fn pull_through_refresh_resolved_keeps_the_token_off_the_git_arguments() {
    let at = Linked::new().await;
    at.remote
        .add_commit("acme", "portal", "CHANGELOG.md", "# Changes\n");
    let pulled = pull_branch(&at.clone(), REPO, "main", &at.secret).await;
    let text = format!("{pulled:?}");
    at.assert_only_offered("pull", &text);
    assert!(pulled.is_ok(), "{text}");
    assert!(at.clone().join("CHANGELOG.md").exists());
}

/// A pull moves the checked-out branch and no other, and never over a commit made here.
#[tokio::test]
async fn a_pull_that_cannot_simply_move_forward_changes_nothing_and_says_why() {
    let at = Linked::new().await;
    at.remote.add_commit("acme", "portal", "NEXT.md", "next\n");
    let mine = at.commit_on("work");
    let other = pull_branch(&at.clone(), REPO, "main", &at.secret).await;
    let why = other.expect_err("main is not checked out").to_string();
    assert!(why.contains("main is not the checked-out branch"), "{why}");

    crate::test_git::git(&at.clone(), &["checkout", "-q", "main"]);
    crate::test_git::git(&at.clone(), &["merge", "-q", "--ff-only", "work"]);
    let diverged = pull_branch(&at.clone(), REPO, "main", &at.secret).await;
    let why = diverged.expect_err("main has diverged").to_string();
    assert!(why.contains("diverged"), "{why}");
    assert_eq!(
        crate::test_git::git(&at.clone(), &["rev-parse", "HEAD"]),
        mine
    );
    assert!(!at.clone().join("NEXT.md").exists());
}

#[tokio::test]
async fn fetch_branch_keeps_the_token_off_the_git_arguments() {
    let at = Linked::new().await;
    at.remote.add_commit("acme", "portal", "NEXT.md", "next\n");
    let fetched = fetch_branch(&at.clone(), REPO, "main", &at.secret).await;
    let text = format!("{fetched:?}");
    at.assert_only_offered("fetch", &text);
    assert!(fetched.is_ok(), "{text}");
    assert_eq!(
        crate::test_git::git(&at.clone(), &["rev-parse", "refs/remotes/origin/main"]),
        at.head_on_remote("main"),
        "origin/main is current"
    );
    assert!(!at.clone().join("NEXT.md").exists(), "nothing is merged");

    let missing = fetch_branch(&at.clone(), REPO, "no-such-branch", &at.secret).await;
    let why = missing.expect_err("the branch is not there").to_string();
    assert!(why.contains("no-such-branch"), "{why}");
}

#[tokio::test]
async fn push_branch_keeps_the_token_off_the_git_arguments() {
    let at = Linked::new().await;
    let commit = at.commit_on("work");
    let pushed = push_branch(&own_project(), &at.clone(), REPO, "work", &at.secret).await;
    let text = format!("{pushed:?}");
    at.assert_only_offered("push", &text);
    assert!(pushed.is_ok(), "{text}");
    assert_eq!(at.head_on_remote("work"), commit);

    // A refused token: a plain failure that holds neither token.
    let wrong = made_up_token();
    let refused = push_branch(&own_project(), &at.clone(), REPO, "work", &wrong).await;
    let why = refused.expect_err("the token is wrong").to_string();
    assert!(!contains_token(
        why.as_bytes(),
        &Token::new(&wrong).unwrap()
    ));
    at.assert_only_offered("refused push", &why);
}

/// The push of the governance branch replaces what the remote had, and records the upstream
/// without the token.
#[tokio::test]
async fn the_governed_push_keeps_the_token_off_the_git_arguments() {
    let at = Linked::new().await;
    let branch = "camerata/onboard-governance";
    let mut heads = Vec::new();
    for text in ["one\n", "two\n"] {
        // The second round starts over from main, so its push is not a fast-forward.
        crate::test_git::git(&at.clone(), &["checkout", "-q", "main"]);
        if !heads.is_empty() {
            crate::test_git::git(&at.clone(), &["branch", "-q", "-D", branch]);
        }
        let applied = apply_local(
            &own_project(),
            &at.clone(),
            REPO,
            None,
            branch,
            &[("AGENTS.md".to_string(), text.to_string())],
            "rules",
            &at.secret,
            true,
            true,
        )
        .await;
        let said = format!("{applied:?}");
        at.assert_only_offered("governed push", &said);
        assert!(applied.is_ok(), "{said}");
        let head = crate::test_git::git(&at.clone(), &["rev-parse", "HEAD"]);
        assert_eq!(at.head_on_remote(branch), head);
        heads.push(head);
    }
    assert_ne!(heads[0], heads[1]);
    let upstream = format!("branch.{branch}.remote");
    assert_eq!(
        crate::test_git::git(&at.clone(), &["config", "--get", &upstream]),
        "origin"
    );
}

#[tokio::test]
async fn the_refetch_url_holds_no_token() {
    use crate::client_source::remote::{clone_full_from, probe_remote_from, GitRemotes};
    let secret = made_up_token();
    let url = GitRemotes::default().fetch_url(REPO);
    assert_eq!(url, clean_url(REPO));

    // The same steps still reach a private repository, with the token as the answer to its
    // request for credentials.
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let url = remote.url("acme", "portal");
    let (logs, _guard) = capture_logs();
    let head = probe_remote_from(&url, REPO, &secret).await.unwrap();
    assert_eq!(head.default_branch.as_deref(), Some("main"));
    let root = tempfile::tempdir().unwrap();
    clone_full_from(&url, REPO, &root.path().join(REPO), &secret)
        .await
        .unwrap();
    assert!(root.path().join(REPO).join("README.md").exists());
    assert_token_only_in_authorization("refetch", &secret, &remote, &logs.text());
}

/// A linked folder brings its own git configuration. It decides neither where a network step goes
/// nor who is offered the token.
#[tokio::test]
async fn a_folders_own_git_configuration_does_not_redirect_a_network_step() {
    let at = Linked::new().await;
    let other = remote_with_portal(Access::Token(made_up_token()));
    let aimed_at = format!("url.{}.insteadOf", other.url("acme", "portal"));
    let ours = at.remote.url("acme", "portal");
    crate::test_git::git(&at.clone(), &["config", &aimed_at, &ours]);
    at.commit_on("work");
    crate::test_git::git(&at.clone(), &["checkout", "-q", "main"]);
    at.remote.add_commit("acme", "portal", "NEXT.md", "next\n");

    let refreshed = crate::workspace::refresh_resolved(&at.clone(), REPO, &at.secret).await;
    let pushed = push_branch(&own_project(), &at.clone(), REPO, "work", &at.secret).await;

    assert!(
        other.requests().is_empty(),
        "a step went to the address the folder names: {:?}",
        other
            .requests()
            .iter()
            .map(|r| (&r.target, r.authorization.is_some()))
            .collect::<Vec<_>>()
    );
    assert_eq!(refreshed.detail, "on main · clean");
    assert!(pushed.is_ok(), "{pushed:?}");
}

/// The update moves the branch forward without starting the folder's own hooks.
#[cfg(unix)]
#[tokio::test]
async fn an_update_starts_no_hook_of_the_folder() {
    use std::os::unix::fs::PermissionsExt;
    let at = Linked::new().await;
    let hook = at.clone().join(".git/hooks/post-merge");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\ntouch ran-the-hook\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    at.remote.add_commit("acme", "portal", "NEXT.md", "next\n");
    let refreshed = crate::workspace::refresh_resolved(&at.clone(), REPO, &at.secret).await;
    assert!(at.clone().join("NEXT.md").exists(), "{refreshed:?}");
    assert!(!at.clone().join("ran-the-hook").exists());
}
