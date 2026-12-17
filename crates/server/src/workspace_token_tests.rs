//! The readiness gate's clone (`workspace::clone_or_pull`) never lets the GitHub token be read
//! (#1197). The token in every test is made up when the test runs.
//!
//! The token is searched for in every place it could be read: the command line and environment
//! of every `git` the call started, the requests the test remote received (apart from the
//! `Authorization` header it is meant to travel in), the clone's own files, the log, and the
//! text the call returns. The failure paths (a bad address, refused credentials, an unreachable
//! host, a folder that is already there) are searched the same way.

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

/// Fail when `secret` is in any place a person or another program could read it.
fn assert_token_nowhere(label: &str, secret: &str, root: &Path, out: &RepoCheckout) {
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
