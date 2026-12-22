//! The readiness gate's clone (`workspace::clone_or_pull`) never lets the GitHub token be read
//! (#1197). The token in every test is made up when the test runs.
//!
//! The token is searched for in every place it could be read: the command line and environment
//! of every `git` the call started, the requests the test remote received (apart from the
//! `Authorization` header it is meant to travel in), the clone's own files, the log and the
//! text the call returns. The failure paths (a bad address, refused credentials, an unreachable
//! host and a folder that is already there) are searched the same way.

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;

use crate::add_by_url::test_remote::{Access, TestRemote};
use crate::add_by_url::token_guard::{contains_token, Token};
use crate::workspace::{clean_url, clone_or_pull, test_seams, RepoCheckout};

const REPO: &str = "acme/portal";

/// A value shaped like a GitHub token, made up when the test runs.
fn made_up_token() -> String {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!(
        "ghp_{:032x}",
        (nanos ^ (u128::from(std::process::id()) << 64)) + u128::from(n)
    )
}

/// Everything the `tracing` calls of one test wrote.
#[derive(Clone, Default)]
struct LogBuf(Arc<Mutex<Vec<u8>>>);

impl Write for LogBuf {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuf {
    type Writer = LogBuf;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn capture_logs() -> (LogBuf, tracing::subscriber::DefaultGuard) {
    let buf = LogBuf::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buf.clone())
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    (buf, guard)
}

impl LogBuf {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// Aim GitHub's address for `acme/portal` at the test remote, on this thread.
fn github_is(remote: &TestRemote) -> test_seams::RewriteGuard {
    let (owner, name) = REPO.split_once('/').unwrap();
    test_seams::rewrite_remote(&clean_url(REPO), &remote.url(owner, name))
}

fn remote_with_portal(access: Access) -> TestRemote {
    let remote = TestRemote::start(access);
    remote.add_repo(
        "acme",
        "portal",
        &[
            ("README.md", "# Portal\n"),
            ("src/main.rs", "fn main() {}\n"),
        ],
    );
    remote
}

/// The first file under `dir`, at any depth, that holds the token in any form.
fn file_holding(dir: &Path, token: &Token) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "objects") {
                continue;
            }
            if let Some(found) = file_holding(&path, token) {
                return Some(found);
            }
        } else if std::fs::read(&path).is_ok_and(|bytes| contains_token(&bytes, token)) {
            return Some(path);
        }
    }
    None
}

/// Fail when `secret` is in a command line, an environment value or the text the call returned.
fn assert_token_not_in_commands_or_text(label: &str, secret: &str, out: &RepoCheckout) {
    let token = Token::new(secret).unwrap();
    for command in test_seams::started_commands() {
        assert!(
            !contains_token(command.as_bytes(), &token),
            "{label}: the token is on a git command line or in its environment: {command}"
        );
    }
    for text in [&out.detail, &out.path, &out.repo] {
        assert!(
            !contains_token(text.as_bytes(), &token),
            "{label}: the token is in the text the call returned: {text}"
        );
    }
}

/// Fail when `secret` is in any place a person or another program could read it.
fn assert_token_nowhere(label: &str, secret: &str, root: &Path, out: &RepoCheckout) {
    assert_token_not_in_commands_or_text(label, secret, out);
    let token = Token::new(secret).unwrap();
    let repo_dir = root.join(REPO);
    if let Some(found) = file_holding(&repo_dir.join(".git"), &token) {
        panic!("{label}: the token is in {}", found.display());
    }
    if repo_dir.join(".git/config").exists() {
        let config = std::fs::read_to_string(repo_dir.join(".git/config")).unwrap();
        assert!(
            !config.contains(secret),
            "{label}: .git/config holds the token"
        );
    }
}

/// Fail when `secret` is in the log, in any request address or in any header other than the
/// `Authorization` header it is meant to travel in.
fn assert_token_only_in_authorization(label: &str, secret: &str, remote: &TestRemote, logs: &str) {
    let token = Token::new(secret).unwrap();
    for request in remote.requests() {
        assert!(
            !contains_token(request.target.as_bytes(), &token)
                && !contains_token(request.other_headers.as_bytes(), &token),
            "{label}: the token travelled outside the Authorization header: {request:?}"
        );
    }
    assert!(
        !contains_token(logs.as_bytes(), &token),
        "{label}: the token is in the log: {logs}"
    );
}

// ── The clone and the pull, with the token travelling only in the Authorization header ──────

#[tokio::test]
async fn the_token_is_on_no_command_line_and_in_no_file_when_the_gate_clones_and_pulls() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    // The command lines first: they are what the issue is about, and they hold the token
    // whether or not the clone worked.
    assert_token_nowhere("after the clone", &secret, root.path(), &first);
    assert!(first.cloned, "the clone failed: {}", first.detail);
    assert_eq!(first.branch.as_deref(), Some("main"), "{}", first.detail);
    assert!(root.path().join(REPO).join("README.md").is_file());

    // The remote was asked with the token as the password of `x-access-token`, in the
    // Authorization header, and nowhere else.
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{secret}"))
    );
    let requests = remote.requests();
    assert!(
        requests
            .iter()
            .any(|r| r.authorization.as_deref() == Some(expected.as_str())),
        "the token was never offered to the remote"
    );
    let token = Token::new(&secret).unwrap();
    for request in &requests {
        assert!(
            !contains_token(request.target.as_bytes(), &token)
                && !contains_token(request.other_headers.as_bytes(), &token),
            "the token travelled outside the Authorization header: {request:?}"
        );
    }

    // The pull half: a new commit on the remote reaches the clone, with the same guarantees.
    remote.add_commit("acme", "portal", "CHANGELOG.md", "# Changes\n");
    let before = remote.requests().len();
    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert_token_nowhere("after the pull", &secret, root.path(), &second);
    assert!(second.cloned, "{}", second.detail);
    let changelog = root.path().join(REPO).join("CHANGELOG.md");
    assert!(
        changelog.is_file(),
        "the pull did not bring the new commit: status {:?}, log {}",
        second.detail,
        logs.text()
    );
    assert_eq!(std::fs::read_to_string(changelog).unwrap(), "# Changes\n");
    let pulled = &remote.requests()[before..];
    assert!(
        pulled
            .iter()
            .any(|r| r.authorization.as_deref() == Some(expected.as_str())),
        "the pull never offered the token to the remote"
    );
    for request in pulled {
        assert!(
            !contains_token(request.target.as_bytes(), &token)
                && !contains_token(request.other_headers.as_bytes(), &token),
            "the pull sent the token outside the Authorization header: {request:?}"
        );
    }
    assert!(
        !contains_token(logs.text().as_bytes(), &token),
        "the token is in the log: {}",
        logs.text()
    );
}

// ── Every failure path ───────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn every_failure_path_returns_text_and_leaves_files_without_the_token() {
    let secret = made_up_token();
    let wrong = made_up_token();
    let (logs, _guard) = capture_logs();

    // 1. A bad address: no network, no folder.
    for bad in [
        "acme/portal/extra",
        "../escape",
        "not a repo",
        "\u{0}__single_repo__",
    ] {
        let root = tempfile::tempdir().unwrap();
        let out = clone_or_pull(root.path(), bad, &secret).await;
        assert!(!out.cloned && !out.detail.is_empty(), "{bad}: {out:?}");
        assert_token_nowhere(&format!("bad address {bad:?}"), &secret, root.path(), &out);
        assert!(
            std::fs::read_dir(root.path()).unwrap().next().is_none(),
            "a bad address {bad:?} made something in the workspace"
        );
    }

    // 2. Refused credentials, on a first clone and on a pull. The token offered is the wrong
    //    one: the remote answers 401 the way GitHub does.
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let refused = clone_or_pull(root.path(), REPO, &wrong).await;
    assert!(!refused.cloned, "{refused:?}");
    assert!(!refused.detail.is_empty());
    assert_token_nowhere("refused on clone", &wrong, root.path(), &refused);
    assert!(
        !root.path().join(REPO).exists(),
        "a refused clone left a folder"
    );

    let good = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(good.cloned, "{}", good.detail);
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");
    let refused_pull = clone_or_pull(root.path(), REPO, &wrong).await;
    assert_token_nowhere("refused on pull", &wrong, root.path(), &refused_pull);
    assert!(
        !root.path().join(REPO).join("NEXT.md").exists(),
        "a pull with a refused token still changed the clone"
    );
    assert!(
        refused_pull.detail.contains("not updated") || refused_pull.detail.contains("not accept"),
        "a failed update must say so, not report the clone as current: {}",
        refused_pull.detail
    );
    drop(github);

    // 3. An unreachable host, on a first clone and on a pull.
    let mut gone = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&gone);
    let root_gone = tempfile::tempdir().unwrap();
    let first = clone_or_pull(root_gone.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    gone.stop();
    let unreachable_pull = clone_or_pull(root_gone.path(), REPO, &secret).await;
    assert_token_nowhere(
        "unreachable on pull",
        &secret,
        root_gone.path(),
        &unreachable_pull,
    );
    assert!(
        unreachable_pull.detail.contains("not updated"),
        "{}",
        unreachable_pull.detail
    );
    let root_fresh = tempfile::tempdir().unwrap();
    let unreachable_clone = clone_or_pull(root_fresh.path(), REPO, &secret).await;
    assert!(!unreachable_clone.cloned, "{unreachable_clone:?}");
    assert_token_nowhere(
        "unreachable on clone",
        &secret,
        root_fresh.path(),
        &unreachable_clone,
    );
    assert!(!root_fresh.path().join(REPO).exists());

    // 4. A folder that is already there and is not a clone.
    let live = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&live);
    let root_taken = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root_taken.path().join(REPO)).unwrap();
    std::fs::write(root_taken.path().join(REPO).join("notes.txt"), "mine\n").unwrap();
    let taken = clone_or_pull(root_taken.path(), REPO, &secret).await;
    assert!(!taken.cloned, "{taken:?}");
    assert!(taken.detail.contains("already exists"), "{}", taken.detail);
    assert_token_nowhere("folder already there", &secret, root_taken.path(), &taken);
    assert_eq!(
        std::fs::read_to_string(root_taken.path().join(REPO).join("notes.txt")).unwrap(),
        "mine\n",
        "the operator's own file was touched"
    );

    // Nothing above reached the log with a token in it either.
    for secret in [&secret, &wrong] {
        let token = Token::new(secret).unwrap();
        assert!(
            !contains_token(logs.text().as_bytes(), &token),
            "a token is in the log: {}",
            logs.text()
        );
    }
}

// ── A branch that is not updated says why and is never called clean ──────────────────────────

#[tokio::test]
async fn a_branch_with_no_namesake_on_origin_is_not_updated_and_says_why() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    let clone = root.path().join(REPO);
    crate::test_git::git(&clone, &["checkout", "-q", "-b", "feature"]);
    // A tracking ref left behind by an earlier fetch: nothing prunes it, so the update must
    // decide from the branches this fetch advertised, not from this leftover ref.
    crate::test_git::git(
        &clone,
        &["update-ref", "refs/remotes/origin/feature", "HEAD"],
    );

    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(second.cloned, "{}", second.detail);
    assert_eq!(
        second.branch.as_deref(),
        Some("feature"),
        "{}",
        second.detail
    );
    assert!(
        second
            .detail
            .contains("not updated: origin has no branch feature"),
        "{}",
        second.detail
    );
    assert!(!second.detail.contains("clean"), "{}", second.detail);
    assert_token_nowhere("branch with no namesake", &secret, root.path(), &second);
    assert_token_only_in_authorization("branch with no namesake", &secret, &remote, &logs.text());
}

#[tokio::test]
async fn a_detached_head_is_not_updated_and_never_reported_as_clean() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    let clone = root.path().join(REPO);
    crate::test_git::git(&clone, &["checkout", "-q", "--detach", "HEAD"]);
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");

    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(second.cloned, "{}", second.detail);
    assert!(
        second.detail.contains("not updated: HEAD is detached"),
        "{}",
        second.detail
    );
    assert!(!second.detail.contains("clean"), "{}", second.detail);
    assert!(
        !clone.join("NEXT.md").exists(),
        "a detached HEAD was moved forward"
    );
    assert_token_nowhere("detached HEAD", &secret, root.path(), &second);
    assert_token_only_in_authorization("detached HEAD", &secret, &remote, &logs.text());
}

#[tokio::test]
async fn a_branch_that_cannot_be_read_is_not_updated_and_never_reported_as_clean() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    let clone = root.path().join(REPO);
    // HEAD names a branch that has no commit yet, so `rev-parse --abbrev-ref HEAD` fails.
    crate::test_git::git(&clone, &["symbolic-ref", "HEAD", "refs/heads/unborn"]);
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");

    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(second.cloned, "{}", second.detail);
    assert!(
        second
            .detail
            .contains("not updated: the checked-out branch could not be read"),
        "{}",
        second.detail
    );
    assert!(!second.detail.contains("clean"), "{}", second.detail);
    assert!(
        !clone.join("NEXT.md").exists(),
        "an unreadable branch was moved forward"
    );
    assert_token_nowhere("unreadable branch", &secret, root.path(), &second);
    assert_token_only_in_authorization("unreadable branch", &secret, &remote, &logs.text());
}

#[tokio::test]
async fn a_diverged_branch_is_not_updated_and_never_reported_as_clean() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    let clone = root.path().join(REPO);
    std::fs::write(clone.join("LOCAL.md"), "local work\n").unwrap();
    crate::test_git::commit_all(&clone, "local work");
    remote.add_commit("acme", "portal", "REMOTE.md", "remote work\n");

    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(second.cloned, "{}", second.detail);
    assert!(second.detail.contains("not updated:"), "{}", second.detail);
    assert!(!second.detail.contains("clean"), "{}", second.detail);
    assert!(
        second.detail.to_lowercase().contains("diverg"),
        "{}",
        second.detail
    );
    assert!(clone.join("LOCAL.md").is_file(), "the local work was lost");
    assert!(
        !clone.join("REMOTE.md").exists(),
        "a diverged branch was moved forward"
    );
    assert_token_nowhere("diverged branch", &secret, root.path(), &second);
    assert_token_only_in_authorization("diverged branch", &secret, &remote, &logs.text());
}

// ── An old clone that holds the token and a repository the remote answers 404 for ───────────

#[tokio::test]
async fn a_clone_with_the_token_in_its_git_config_is_not_updated_and_says_why() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    let clone = root.path().join(REPO);
    // An old hand-made clone: its .git/config holds the token in the origin address.
    let token_url = format!("https://x-access-token:{secret}@github.com/{REPO}.git");
    crate::test_git::git(&clone, &["remote", "set-url", "origin", &token_url]);
    assert!(
        std::fs::read_to_string(clone.join(".git/config"))
            .unwrap()
            .contains(&secret),
        "the test did not plant the token in .git/config"
    );
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");

    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(second.cloned, "{}", second.detail);
    assert!(second.detail.contains("not updated"), "{}", second.detail);
    assert!(
        second
            .detail
            .contains("access token was found in the files"),
        "{}",
        second.detail
    );
    assert!(!second.detail.contains("clean"), "{}", second.detail);
    assert!(
        !clone.join("NEXT.md").exists(),
        "the clone was moved forward despite the token in its files"
    );
    assert_token_not_in_commands_or_text("token in .git/config", &secret, &second);
    assert_token_only_in_authorization("token in .git/config", &secret, &remote, &logs.text());
}

#[tokio::test]
async fn a_repository_the_remote_answers_404_for_is_not_cloned_or_updated_and_says_why() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    // A clone of a repository the remote does not have.
    {
        let _missing_github =
            test_seams::rewrite_remote(&clean_url("acme/missing"), &remote.url("acme", "missing"));
        let missing = clone_or_pull(root.path(), "acme/missing", &secret).await;
        assert!(!missing.cloned, "{missing:?}");
        assert!(
            missing
                .detail
                .contains("GitHub has no repository acme/missing"),
            "{}",
            missing.detail
        );
        assert!(
            missing.detail.contains("the saved token cannot see it"),
            "{}",
            missing.detail
        );
        assert_token_nowhere("404 on clone", &secret, root.path(), &missing);
        assert!(!root.path().join("acme/missing").exists());
    }

    // A clone whose repository the remote now answers 404 for.
    let github = github_is(&remote);
    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");
    drop(github);
    let _missing_github =
        test_seams::rewrite_remote(&clean_url(REPO), &remote.url("acme", "missing"));
    let pulled = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(pulled.cloned, "{}", pulled.detail);
    assert!(pulled.detail.contains("not updated"), "{}", pulled.detail);
    assert!(
        pulled
            .detail
            .contains("GitHub has no repository acme/portal"),
        "{}",
        pulled.detail
    );
    assert!(!pulled.detail.contains("clean"), "{}", pulled.detail);
    assert!(
        !root.path().join(REPO).join("NEXT.md").exists(),
        "a 404 update still moved the clone forward"
    );
    assert_token_nowhere("404 on pull", &secret, root.path(), &pulled);
    assert_token_only_in_authorization("404 on pull", &secret, &remote, &logs.text());
}

#[tokio::test]
async fn uncommitted_changes_to_a_file_named_divergence_are_reported_as_uncommitted() {
    let secret = made_up_token();
    let remote = TestRemote::start(Access::Token(secret.clone()));
    remote.add_repo(
        "acme",
        "portal",
        &[
            ("README.md", "# Portal\n"),
            ("docs/divergence.md", "original\n"),
        ],
    );
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    let clone = root.path().join(REPO);
    std::fs::write(clone.join("docs/divergence.md"), "local edit\n").unwrap();
    remote.add_commit("acme", "portal", "docs/divergence.md", "remote edit\n");

    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(second.cloned, "{}", second.detail);
    assert!(
        second
            .detail
            .contains("not updated: the working tree has uncommitted changes"),
        "{}",
        second.detail
    );
    assert!(
        !second.detail.to_lowercase().contains("diverg"),
        "a file name was read as a diverged branch: {}",
        second.detail
    );
    assert_eq!(
        std::fs::read_to_string(clone.join("docs/divergence.md")).unwrap(),
        "local edit\n",
        "the local edit was overwritten"
    );
    assert_token_nowhere("dirty tree", &secret, root.path(), &second);
    assert_token_only_in_authorization("dirty tree", &secret, &remote, &logs.text());
}

// ── Every sentence a refused fast-forward can produce ────────────────────────────────────────

#[test]
fn fast_forward_failure_reason_returns_each_sentence_it_can_give() {
    // Diverged, by the ancestry check and by git's own wording.
    assert_eq!(
        super::fast_forward_failure_reason("main", "", true),
        "local branch main and origin/main have diverged"
    );
    assert_eq!(
        super::fast_forward_failure_reason(
            "main",
            "fatal: Not possible to fast-forward, aborting.",
            false
        ),
        "local branch main and origin/main have diverged"
    );

    // A dirty working tree, by each wording git uses.
    for stderr in [
        "error: Your local changes to the following files would be overwritten by merge:",
        "error: The following untracked working tree files would be overwritten by merge:",
        "error: The following files would be overwritten by merge:",
    ] {
        assert_eq!(
            super::fast_forward_failure_reason("main", stderr, false),
            "the working tree has uncommitted changes",
            "{stderr}"
        );
    }

    // Any other refusal: git's first non-empty line, trimmed.
    assert_eq!(
        super::fast_forward_failure_reason(
            "main",
            "\n  error: Unable to create '.git/index.lock': File exists.\nAnother git process",
            false
        ),
        "error: Unable to create '.git/index.lock': File exists."
    );

    // No line at all: name the branch instead of returning an empty sentence.
    assert_eq!(
        super::fast_forward_failure_reason("main", " \n\t\n", false),
        "git could not fast-forward main"
    );

    // A secret in git's first line is scrubbed before it is returned.
    let secret = made_up_token();
    let token = Token::new(&secret).unwrap();
    let sentence = super::fast_forward_failure_reason("main", &format!("fatal: {secret}"), false);
    assert!(
        !contains_token(sentence.as_bytes(), &token),
        "the token was returned: {sentence}"
    );
}

#[tokio::test]
async fn a_fast_forward_refused_for_another_reason_shows_gits_first_line() {
    let secret = made_up_token();
    let remote = remote_with_portal(Access::Token(secret.clone()));
    let _github = github_is(&remote);
    let root = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let first = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(first.cloned, "{}", first.detail);
    let clone = root.path().join(REPO);
    // A stale index lock makes git refuse the merge with a message that is neither divergence
    // nor a dirty tree, so the fallback in fast_forward_failure_reason is used.
    std::fs::write(clone.join(".git/index.lock"), "another git process\n").unwrap();
    remote.add_commit("acme", "portal", "NEXT.md", "next\n");

    let second = clone_or_pull(root.path(), REPO, &secret).await;
    assert!(second.cloned, "{}", second.detail);
    assert!(second.detail.contains("not updated:"), "{}", second.detail);
    assert!(!second.detail.contains("clean"), "{}", second.detail);
    assert!(
        second.detail.contains("index.lock"),
        "git's first line was not shown: {}",
        second.detail
    );
    assert!(
        !clone.join("NEXT.md").exists(),
        "the branch moved forward despite the refused merge"
    );
    assert_token_nowhere("index lock", &secret, root.path(), &second);
    assert_token_only_in_authorization("index lock", &secret, &remote, &logs.text());
}

#[path = "workspace_refresh_token_tests.rs"]
mod refresh;

#[path = "workspace_network_token_tests.rs"]
mod network;
