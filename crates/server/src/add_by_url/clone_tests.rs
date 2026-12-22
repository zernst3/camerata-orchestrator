//! The clone behind "Add a repository by GitHub address" (#1186), against a remote the test
//! serves on a loopback port. The token in every test is made up when the test runs; the tests
//! search for it after a clone and after each failure: in the requests the remote received, in
//! the clone's own files, in the log and in every message.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::address::GithubRepo;
use super::clone::{
    clone_repo, destination, join_failure, move_into_place, token_may_travel, CloneError, CloneJob,
};
use super::progress::{CloneProgress, Stage};
use super::test_remote::{Access, Fault, TestRemote};
use super::token_guard::{contains_token, scrub, Token};

// ── The rig ───────────────────────────────────────────────────────────────────────────────

/// A value shaped like a GitHub token, made up when the test runs.
fn made_up_token() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!(
        "ghp_{:032x}",
        (nanos ^ (u128::from(std::process::id()) << 64)) + u128::from(n)
    )
}

fn job(
    remote: &TestRemote,
    owner: &str,
    name: &str,
    parent: &Path,
    token: Option<&str>,
) -> CloneJob {
    CloneJob {
        repo: GithubRepo {
            owner: owner.to_string(),
            name: name.to_string(),
        },
        remote_url: remote.url(owner, name),
        token: token.and_then(Token::new),
        parent: parent.to_path_buf(),
        create_parent: false,
        keep_parent: false,
    }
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

/// The first file under `dir`, at any depth, that holds the token in any form.
fn file_holding(dir: &Path, token: &Token) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = file_holding(&path, token) {
                return Some(found);
            }
        } else if std::fs::read(&path).is_ok_and(|bytes| contains_token(&bytes, token)) {
            return Some(path);
        }
    }
    None
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

const FILES: [(&str, &str); 2] = [
    ("README.md", "# Portal\n"),
    ("src/main.rs", "fn main() {}\n"),
];

// ── A clone that works ───────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_public_repository_clones_with_no_token_and_leaves_one_folder() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let parent = tempfile::tempdir().unwrap();

    let cloned = clone_repo(
        job(&remote, "acme", "portal", parent.path(), None),
        CloneProgress::new(),
    )
    .await
    .expect("a public repository needs no token");

    assert_eq!(cloned.repo, "acme/portal");
    assert_eq!(cloned.path, parent.path().join("acme").join("portal"));
    assert_eq!(cloned.branch, "main");
    assert_eq!(
        std::fs::read_to_string(cloned.path.join("README.md")).unwrap(),
        "# Portal\n"
    );
    assert_eq!(
        std::fs::read_to_string(cloned.path.join("src/main.rs")).unwrap(),
        "fn main() {}\n"
    );
    // The hidden working folder is gone and nothing else is beside the owner folder.
    assert_eq!(names(parent.path()), ["acme"]);
    assert_eq!(names(&parent.path().join("acme")), ["portal"]);
    // The clone records the tokenless address, and every branch.
    let config = std::fs::read_to_string(cloned.path.join(".git/config")).unwrap();
    assert!(
        config.contains(&format!("url = {}", remote.url("acme", "portal"))),
        "{config}"
    );
    assert!(
        config.contains("+refs/heads/*:refs/remotes/origin/*"),
        "{config}"
    );
}

#[tokio::test]
async fn a_clone_goes_through_downloading_and_writing_the_files_and_ends_finishing() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let parent = tempfile::tempdir().unwrap();
    let progress = CloneProgress::new();

    clone_repo(
        job(&remote, "acme", "portal", parent.path(), None),
        progress.clone(),
    )
    .await
    .unwrap();

    let seen = progress.stages_seen();
    assert_eq!(seen.first(), Some(&Stage::Contacting), "{seen:?}");
    assert_eq!(seen.last(), Some(&Stage::Finishing), "{seen:?}");
    let at = |stage| seen.iter().position(|s| *s == stage);
    assert!(
        at(Stage::Downloading).is_some(),
        "no download stage in {seen:?}"
    );
    assert!(
        at(Stage::Downloading) < at(Stage::CheckingOut)
            && at(Stage::CheckingOut) < at(Stage::Finishing),
        "stages out of order: {seen:?}"
    );
    assert_eq!(progress.snapshot().stage, Stage::Finishing);
}

// ── The token goes nowhere it could be read ──────────────────────────────────────────────

#[tokio::test]
async fn a_private_repository_clones_with_the_saved_token_and_the_token_reaches_only_the_authorization_header(
) {
    let token = made_up_token();
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "portal", &FILES);
    let parent = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let cloned = clone_repo(
        job(&remote, "acme", "portal", parent.path(), Some(&token)),
        CloneProgress::new(),
    )
    .await
    .expect("the saved token opens the private repository");
    let secret = Token::new(&token).unwrap();

    // It was used: GitHub's own question was answered with the token as the password.
    use base64::Engine as _;
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"))
    );
    let requests = remote.requests();
    assert!(
        requests
            .iter()
            .any(|r| r.authorization.as_deref() == Some(expected.as_str())),
        "no request carried the token: {requests:#?}"
    );
    // It travelled in that header and nowhere else: not in any address, not in any other header.
    for request in &requests {
        assert!(
            !contains_token(request.target.as_bytes(), &secret),
            "the token is in a request address: {}",
            request.target
        );
        assert!(
            !contains_token(request.other_headers.as_bytes(), &secret),
            "the token is in a header: {}",
            request.other_headers
        );
    }
    // Nothing the clone left on disk holds it: config, reflog, FETCH_HEAD, packed refs, files.
    assert_eq!(file_holding(parent.path(), &secret), None);
    let config = std::fs::read_to_string(cloned.path.join(".git/config")).unwrap();
    assert!(
        config.contains(&format!("url = {}", remote.url("acme", "portal"))),
        "{config}"
    );
    assert!(
        !config.contains('@'),
        "the remote address has a user part: {config}"
    );
    // The log does not hold it, and neither does anything printed of the result.
    assert!(
        !contains_token(logs.text().as_bytes(), &secret),
        "{}",
        logs.text()
    );
    assert!(!format!("{cloned:?}").contains(&token));
}

#[tokio::test]
async fn without_a_token_a_private_repository_says_so_and_leaves_nothing() {
    let token = made_up_token();
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "portal", &FILES);
    let parent = tempfile::tempdir().unwrap();

    let error = clone_repo(
        job(&remote, "acme", "portal", parent.path(), None),
        CloneProgress::new(),
    )
    .await
    .expect_err("GitHub asks for a token and none is saved");

    assert_eq!(
        error,
        CloneError::NoToken {
            repo: "acme/portal".to_string()
        }
    );
    let message = error.message();
    assert!(
        message.contains("no GitHub token is saved") && message.contains("Settings"),
        "{message}"
    );
    assert_eq!(
        names(parent.path()),
        Vec::<String>::new(),
        "a folder was left behind"
    );
}

#[tokio::test]
async fn a_token_github_does_not_accept_is_named_and_is_never_shown_or_logged() {
    let good = made_up_token();
    let bad = made_up_token();
    let remote = TestRemote::start(Access::Token(good));
    remote.add_repo("acme", "portal", &FILES);
    let parent = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let error = clone_repo(
        job(&remote, "acme", "portal", parent.path(), Some(&bad)),
        CloneProgress::new(),
    )
    .await
    .expect_err("the remote does not accept this token");

    assert_eq!(
        error,
        CloneError::TokenRejected {
            repo: "acme/portal".to_string()
        }
    );
    let message = error.message();
    assert!(
        message.contains("did not accept the saved token"),
        "{message}"
    );
    assert!(message.contains("Replace it in Settings"), "{message}");
    let secret = Token::new(&bad).unwrap();
    for shown in [message, format!("{error:?}"), logs.text()] {
        assert!(
            !contains_token(shown.as_bytes(), &secret),
            "the token is in: {shown}"
        );
    }
    assert_eq!(
        names(parent.path()),
        Vec::<String>::new(),
        "a folder was left behind"
    );
}

#[tokio::test]
async fn a_repository_the_token_cannot_see_reads_as_not_found_with_the_token_named_as_the_thing_to_check(
) {
    let token = made_up_token();
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "other", &FILES);
    let parent = tempfile::tempdir().unwrap();
    let (logs, _guard) = capture_logs();

    let error = clone_repo(
        job(&remote, "acme", "portal", parent.path(), Some(&token)),
        CloneProgress::new(),
    )
    .await
    .expect_err("the repository is not served to this token");

    assert_eq!(
        error,
        CloneError::NotFound {
            repo: "acme/portal".to_string(),
            had_token: true
        }
    );
    assert!(
        error.message().contains("the saved token cannot see it"),
        "{}",
        error.message()
    );
    let secret = Token::new(&token).unwrap();
    for shown in [error.message(), format!("{error:?}"), logs.text()] {
        assert!(
            !contains_token(shown.as_bytes(), &secret),
            "the token is in: {shown}"
        );
    }
    assert_eq!(names(parent.path()), Vec::<String>::new());
}

#[tokio::test]
async fn an_unknown_public_address_is_not_found_and_says_to_save_a_token_if_it_is_private() {
    let remote = TestRemote::start(Access::Public);
    let parent = tempfile::tempdir().unwrap();

    let error = clone_repo(
        job(&remote, "acme", "nope", parent.path(), None),
        CloneProgress::new(),
    )
    .await
    .expect_err("the remote serves nothing by that name");

    assert_eq!(
        error,
        CloneError::NotFound {
            repo: "acme/nope".to_string(),
            had_token: false
        }
    );
    assert!(
        error
            .message()
            .contains("If it is private, save a GitHub token in Settings"),
        "{}",
        error.message()
    );
    assert_eq!(names(parent.path()), Vec::<String>::new());
}

// ── No partial folder, and an existing folder is never touched ────────────────────────────

#[tokio::test]
async fn a_destination_that_exists_is_refused_before_any_request_and_left_exactly_as_it_was() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let parent = tempfile::tempdir().unwrap();
    let target = parent.path().join("acme").join("portal");
    std::fs::create_dir_all(target.join("notes")).unwrap();
    std::fs::write(target.join("notes/keep.txt"), "the operator's own work\n").unwrap();

    let error = clone_repo(
        job(&remote, "acme", "portal", parent.path(), None),
        CloneProgress::new(),
    )
    .await
    .expect_err("the destination is there");

    assert_eq!(error, CloneError::TargetExists(target.clone()));
    assert!(
        error.message().contains("nothing was changed"),
        "{}",
        error.message()
    );
    assert_eq!(
        std::fs::read_to_string(target.join("notes/keep.txt")).unwrap(),
        "the operator's own work\n"
    );
    assert_eq!(names(&target), ["notes"]);
    assert_eq!(names(parent.path()), ["acme"]);
    assert!(
        remote.requests().is_empty(),
        "the remote was contacted: {:?}",
        remote.requests()
    );
}

#[tokio::test]
async fn an_empty_folder_or_a_file_at_the_destination_is_refused_too() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let parent = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(parent.path().join("acme/portal")).unwrap();
    let error = clone_repo(
        job(&remote, "acme", "portal", parent.path(), None),
        CloneProgress::new(),
    )
    .await
    .expect_err("an empty folder is still the operator's");
    assert!(matches!(error, CloneError::TargetExists(_)), "{error:?}");

    let other = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(other.path().join("acme")).unwrap();
    std::fs::write(other.path().join("acme/portal"), "a file").unwrap();
    let error = clone_repo(
        job(&remote, "acme", "portal", other.path(), None),
        CloneProgress::new(),
    )
    .await
    .expect_err("a file is there");
    assert!(matches!(error, CloneError::TargetExists(_)), "{error:?}");
    assert_eq!(
        std::fs::read_to_string(other.path().join("acme/portal")).unwrap(),
        "a file"
    );
}

#[test]
fn a_destination_that_appears_while_the_clone_runs_is_never_replaced() {
    let parent = tempfile::tempdir().unwrap();
    let work = parent.path().join(".camerata-clone-x").join("repo");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("cloned.txt"), "from the clone").unwrap();
    let target = parent.path().join("acme").join("portal");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("theirs.txt"), "the operator's own work").unwrap();

    let error = move_into_place(&work, &target, None).expect_err("the folder holds something");

    assert_eq!(error, CloneError::TargetExists(target.clone()));
    assert_eq!(
        std::fs::read_to_string(target.join("theirs.txt")).unwrap(),
        "the operator's own work"
    );
    assert_eq!(names(&target), ["theirs.txt"]);
    assert!(
        work.join("cloned.txt").exists(),
        "the finished clone is still where it was"
    );
}

#[tokio::test]
async fn a_network_failure_says_so_in_one_fixed_sentence_and_leaves_nothing() {
    let token = made_up_token();
    let mut remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "portal", &FILES);
    let address = remote.url("acme", "portal");
    let parent = tempfile::tempdir().unwrap();
    let job = job(&remote, "acme", "portal", parent.path(), Some(&token));
    remote.stop();
    let (logs, _guard) = capture_logs();

    let error = clone_repo(job, CloneProgress::new())
        .await
        .expect_err("nothing answers");

    assert_eq!(error, CloneError::Network);
    assert!(
        error.message().contains("connection to GitHub failed"),
        "{}",
        error.message()
    );
    assert!(!error.message().contains(&address), "{}", error.message());
    let secret = Token::new(&token).unwrap();
    assert!(
        !contains_token(logs.text().as_bytes(), &secret),
        "{}",
        logs.text()
    );
    assert_eq!(names(parent.path()), Vec::<String>::new());
}

#[tokio::test]
async fn a_connection_that_drops_during_the_download_leaves_nothing_and_touches_no_other_folder() {
    let token = made_up_token();
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "portal", &FILES);
    remote.set_fault(Fault::DropThePackRequest);
    let parent = tempfile::tempdir().unwrap();
    // The owner folder already holds another repository: it must come out as it went in.
    std::fs::create_dir_all(parent.path().join("acme/other")).unwrap();
    std::fs::write(parent.path().join("acme/other/file.txt"), "another clone").unwrap();

    let error = clone_repo(
        job(&remote, "acme", "portal", parent.path(), Some(&token)),
        CloneProgress::new(),
    )
    .await
    .expect_err("the pack never arrives");

    assert_eq!(error, CloneError::Network);
    assert_eq!(names(parent.path()), ["acme"]);
    assert_eq!(names(&parent.path().join("acme")), ["other"]);
    assert_eq!(
        std::fs::read_to_string(parent.path().join("acme/other/file.txt")).unwrap(),
        "another clone"
    );
}

#[tokio::test]
async fn a_repository_with_no_commits_is_refused_and_leaves_nothing() {
    let remote = TestRemote::start(Access::Public);
    remote.add_empty_repo("acme", "portal");
    let parent = tempfile::tempdir().unwrap();

    let error = clone_repo(
        job(&remote, "acme", "portal", parent.path(), None),
        CloneProgress::new(),
    )
    .await
    .expect_err("there is nothing to inspect");

    assert_eq!(
        error,
        CloneError::Empty {
            repo: "acme/portal".to_string()
        }
    );
    assert_eq!(names(parent.path()), Vec::<String>::new());
}

#[tokio::test]
async fn a_parent_folder_that_is_not_there_is_named() {
    let remote = TestRemote::start(Access::Public);
    let parent = tempfile::tempdir().unwrap();
    let missing = parent.path().join("not-made");

    let error = clone_repo(
        job(&remote, "acme", "portal", &missing, None),
        CloneProgress::new(),
    )
    .await
    .expect_err("the folder is not there");

    assert_eq!(error, CloneError::ParentMissing(missing.clone()));
    assert!(
        !missing.exists(),
        "the clone must not make the chosen folder"
    );
    assert!(remote.requests().is_empty());
}

#[tokio::test]
async fn a_remote_address_with_a_user_part_is_never_used() {
    let parent = tempfile::tempdir().unwrap();
    let mut job = CloneJob {
        repo: GithubRepo {
            owner: "acme".into(),
            name: "portal".into(),
        },
        remote_url: "https://x-access-token:made-up@github.com/acme/portal.git".to_string(),
        token: None,
        parent: parent.path().to_path_buf(),
        create_parent: false,
        keep_parent: false,
    };
    let error = clone_repo(job, CloneProgress::new())
        .await
        .expect_err("refused");
    assert!(matches!(error, CloneError::Local(_)), "{error:?}");
    assert!(!error.message().contains("made-up"), "{}", error.message());
    assert_eq!(names(parent.path()), Vec::<String>::new());
    job = CloneJob {
        repo: GithubRepo {
            owner: "acme".into(),
            name: "portal".into(),
        },
        remote_url: "https://github.com/acme/portal.git".to_string(),
        token: None,
        parent: parent.path().to_path_buf(),
        create_parent: false,
        keep_parent: false,
    };
    assert_eq!(
        destination(&job.parent, &job.repo),
        parent.path().join("acme").join("portal")
    );
}

// ── The token wrapper, the scrub and the places a panic could print it ────────────────────

#[test]
fn the_token_is_offered_only_to_https_addresses_and_to_the_test_remote() {
    assert!(token_may_travel("https://github.com/acme/portal.git"));
    assert!(!token_may_travel("http://github.com/acme/portal.git"));
    assert!(!token_may_travel("git://github.com/acme/portal.git"));
    assert!(!token_may_travel("ssh://git@github.com/acme/portal.git"));
    assert!(!token_may_travel("file:///tmp/acme/portal.git"));
    assert!(!token_may_travel("http://example.com:80/acme/portal.git"));
    assert!(!token_may_travel(
        "http://127.0.0.1.example.com:80/acme/portal.git"
    ));
    // The loopback address a test serves is the one http exception, in a test build only.
    assert!(token_may_travel("http://127.0.0.1:41234/acme/portal.git"));
}

#[test]
fn the_token_wrapper_prints_nothing_of_the_token() {
    let token = made_up_token();
    let wrapped = Token::new(&token).unwrap();
    for shown in [
        format!("{wrapped:?}"),
        format!("{wrapped:#?}"),
        format!("{:?}", Some(&wrapped)),
    ] {
        assert!(!shown.contains(&token), "{shown}");
    }
    assert!(Token::new("").is_none());
    assert!(
        Token::new("   \n").is_none(),
        "a blank saved value is no token"
    );
}

#[test]
fn the_scrub_masks_the_token_in_every_form_it_can_take() {
    use base64::Engine as _;
    // Characters that change when percent-encoded.
    let raw = format!("{}/+=", made_up_token());
    let token = Token::new(&raw).unwrap();
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{raw}"));
    let encoded: String = raw
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let text = format!(
        "clone of https://x-access-token:{raw}@github.com/acme/portal.git failed; \
         Authorization: Basic {basic}; again as {encoded}; bare {raw}"
    );
    let scrubbed = scrub(&text, Some(&token));
    for form in [raw.as_str(), basic.as_str(), encoded.as_str()] {
        assert!(!scrubbed.contains(form), "{form} survived in {scrubbed}");
    }
    assert!(
        scrubbed.contains("failed"),
        "the rest of the text stays: {scrubbed}"
    );
    // With no token to look for, ordinary text is untouched.
    assert_eq!(scrub("nothing secret here", None), "nothing secret here");
}

#[test]
fn the_scrub_masks_a_secret_shaped_value_even_when_it_is_not_the_saved_token() {
    let leaked = camerata_secrets::fixtures::planted(camerata_secrets::SecretShape::GitHubToken);
    let scrubbed = scrub(&format!("the server echoed {} back", leaked.text), None);
    assert!(!scrubbed.contains(&leaked.value), "{scrubbed}");
}

#[tokio::test]
async fn a_panic_message_that_holds_the_token_is_scrubbed_before_it_is_returned() {
    let token = made_up_token();
    let secret = Token::new(&token).unwrap();
    let message = format!("boom with {token}");
    let joined = tokio::task::spawn_blocking(move || {
        if !message.is_empty() {
            panic!("{message}");
        }
    })
    .await
    .expect_err("the task panicked");

    let error = join_failure(&joined, Some(&secret));

    let shown = format!("{} | {error:?}", error.message());
    assert!(!contains_token(shown.as_bytes(), &secret), "{shown}");
    assert!(matches!(error, CloneError::Local(_)));
}

#[test]
fn every_message_reads_as_a_sentence_and_none_says_scan() {
    let path = PathBuf::from("/work/acme/portal");
    let all = [
        CloneError::ParentMissing(path.clone()),
        CloneError::TargetExists(path),
        CloneError::NoToken {
            repo: "acme/portal".into(),
        },
        CloneError::TokenRejected {
            repo: "acme/portal".into(),
        },
        CloneError::NotFound {
            repo: "acme/portal".into(),
            had_token: true,
        },
        CloneError::NotFound {
            repo: "acme/portal".into(),
            had_token: false,
        },
        CloneError::Network,
        CloneError::Empty {
            repo: "acme/portal".into(),
        },
        CloneError::Local("the disk is full".into()),
        CloneError::Stopped,
    ];
    for error in all {
        let text = error.message();
        assert!(text.ends_with('.'), "{text}");
        assert!(!text.to_lowercase().contains("scan"), "{text}");
        assert!(!text.contains('\u{2014}'), "{text}");
        assert_eq!(text, error.to_string());
    }
}

// ── A folder the operator accepted is made, and only then ─────────────────────────────────

#[tokio::test]
async fn an_accepted_folder_is_made_for_the_clone_and_kept_when_it_works() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let base = tempfile::tempdir().unwrap();
    let parent = base.path().join("Camerata").join("repos");
    let mut job = job(&remote, "acme", "portal", &parent, None);
    job.create_parent = true;

    let cloned = clone_repo(job, CloneProgress::new()).await.unwrap();

    assert_eq!(cloned.path, parent.join("acme").join("portal"));
    assert!(cloned.path.join("README.md").is_file());
}

#[tokio::test]
async fn a_folder_made_for_a_clone_that_fails_is_removed_again_and_one_that_was_there_is_not() {
    let remote = TestRemote::start(Access::Public);
    let base = tempfile::tempdir().unwrap();
    // `Camerata` is the operator's already; `repos` below it is what the clone makes.
    std::fs::create_dir_all(base.path().join("Camerata")).unwrap();
    std::fs::write(base.path().join("Camerata/notes.txt"), "mine").unwrap();
    let parent = base.path().join("Camerata").join("repos");
    let mut job = job(&remote, "acme", "nope", &parent, None);
    job.create_parent = true;

    let error = clone_repo(job, CloneProgress::new()).await.unwrap_err();

    assert!(matches!(error, CloneError::NotFound { .. }), "{error:?}");
    assert!(
        !parent.exists(),
        "the folder the clone made was left behind"
    );
    assert_eq!(names(&base.path().join("Camerata")), ["notes.txt"]);
}

#[tokio::test]
async fn a_folder_is_never_made_unless_it_was_accepted() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let base = tempfile::tempdir().unwrap();
    let parent = base.path().join("Camerata").join("repos");

    let error = clone_repo(
        job(&remote, "acme", "portal", &parent, None),
        CloneProgress::new(),
    )
    .await
    .unwrap_err();

    assert_eq!(error, CloneError::ParentMissing(parent));
    assert_eq!(names(base.path()), Vec::<String>::new());
}
