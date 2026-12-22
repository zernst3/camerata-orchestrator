//! The clone behind "Add a repository by GitHub address".
//!
//! # How the token is handled
//!
//! The token is given to git in memory and nowhere else. The clone runs in this process
//! (gitoxide), the remote address is the tokenless `https://github.com/<owner>/<repo>.git`, and
//! the token is the answer to GitHub's request for credentials: `x-access-token` as the user
//! name and the token as the password, sent in the `Authorization` header of that one request.
//! So the token is never in:
//!
//! * a URL (the remote, the clone's `.git/config`, the reflog and `FETCH_HEAD` all hold the
//!   tokenless one),
//! * a command line or an environment variable (no program is started),
//! * a file Camerata writes.
//!
//! Three more guards stand behind that. Every message is passed through
//! [`scrub`](super::token_guard::scrub) before it is returned or logged. The token is offered
//! only to an `https` address (or, in a test build, a loopback address the test serves). And
//! after the clone the whole `.git` folder is searched for the token: a clone that holds it is
//! discarded, never kept.
//!
//! # No partial folder
//!
//! The clone is made in a hidden folder beside its destination and moved into place only when it
//! is complete. A failure removes that hidden folder (and the owner folder when this call made
//! it and it is empty). A destination that already exists is refused before anything is made,
//! and the move into place never replaces a folder that holds anything.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::address::GithubRepo;
use super::progress::{CloneProgress, Stage};
use super::token_guard::{contains_token, scrub, Token};
use crate::client_source::remote::{classify_git_failure, RefetchError, FULL_CLONE_REFSPEC};

/// What to clone and where.
pub struct CloneJob {
    pub repo: GithubRepo,
    /// The address to clone from, without credentials: GitHub's in the product, a local test
    /// remote's in a test (see `GitRemotes`).
    pub remote_url: String,
    /// The saved token, or `None` when none is saved (a public repository still clones).
    pub token: Option<Token>,
    /// The folder the repository goes under: it lands at `<parent>/<owner>/<repository>`, the
    /// layout every workspace folder already uses.
    pub parent: PathBuf,
    /// Make `parent` (and any folder above it that is missing) first. Set only after the
    /// operator accepted the folder. Whatever this made is removed again if the clone fails,
    /// unless `keep_parent` says otherwise.
    pub create_parent: bool,
    /// `parent` is the saved workspace folder: a clone that fails leaves it, because the setting
    /// still names it and the next clone goes there.
    pub keep_parent: bool,
}

/// A finished clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cloned {
    /// `owner/repository`.
    pub repo: String,
    /// The folder the repository is in.
    pub path: PathBuf,
    /// The branch that is checked out.
    pub branch: String,
}

/// Why a clone did not happen. Every variant reads as a plain sentence ([`Self::message`]) that
/// holds no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneError {
    /// The folder to clone under is not there.
    ParentMissing(PathBuf),
    /// The destination already exists. Nothing was changed.
    TargetExists(PathBuf),
    /// GitHub asked for credentials and none is saved.
    NoToken { repo: String },
    /// GitHub did not accept the saved token.
    TokenRejected { repo: String },
    /// GitHub has no such repository, or the token cannot see it.
    NotFound { repo: String, had_token: bool },
    /// The connection to GitHub failed.
    Network,
    /// The repository has no commits, so there is nothing to inspect.
    Empty { repo: String },
    /// The disk refused (a message with the token scrubbed).
    Local(String),
    /// The clone was stopped.
    Stopped,
}

impl CloneError {
    /// What the operator reads.
    pub fn message(&self) -> String {
        match self {
            Self::ParentMissing(path) => format!(
                "The folder {} does not exist. Choose a folder that does, then add the repository again.",
                path.display()
            ),
            Self::TargetExists(path) => format!(
                "{} already exists, so nothing was cloned and nothing was changed. Choose \
                 another folder, or add that folder as the local repository.",
                path.display()
            ),
            Self::NoToken { repo } => format!(
                "GitHub would not show {repo} without a token, and no GitHub token is saved. \
                 Add one in Settings, then add the repository again."
            ),
            Self::TokenRejected { repo } => format!(
                "GitHub did not accept the saved token for {repo}. It may be expired, revoked or \
                 without access to this repository. Replace it in Settings, then try again."
            ),
            Self::NotFound { repo, had_token: true } => format!(
                "GitHub has no repository {repo}, or the saved token cannot see it. Check the \
                 address, and that the token has access to the repository."
            ),
            Self::NotFound { repo, had_token: false } => format!(
                "GitHub has no repository {repo}. If it is private, save a GitHub token in \
                 Settings and try again."
            ),
            Self::Network => "The connection to GitHub failed, so nothing was cloned and nothing \
                              was changed. Check the network, then try again."
                .to_string(),
            Self::Empty { repo } => format!(
                "{repo} has no commits yet, so there is nothing to inspect. Nothing was cloned."
            ),
            Self::Local(detail) => format!(
                "The clone could not be saved on this computer: {}.",
                detail.trim().trim_end_matches('.')
            ),
            Self::Stopped => "The clone was stopped. Nothing was cloned.".to_string(),
        }
    }
}

impl CloneError {
    /// A stable word for the screen to branch on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ParentMissing(_) => "folder_missing",
            Self::TargetExists(_) => "already_exists",
            Self::NoToken { .. } => "no_token",
            Self::TokenRejected { .. } => "token_rejected",
            Self::NotFound { .. } => "not_found",
            Self::Network => "network",
            Self::Empty { .. } => "empty",
            Self::Local(_) => "local",
            Self::Stopped => "stopped",
        }
    }
}

impl std::fmt::Display for CloneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for CloneError {}

/// `<parent>/<owner>/<repository>`.
pub fn destination(parent: &Path, repo: &GithubRepo) -> PathBuf {
    parent.join(&repo.owner).join(&repo.name)
}

/// Whether the token may be offered to `url`: an `https` address always; a loopback `http` one
/// only in a build with the test remote, because gitoxide itself refuses a password over http
/// unless that build says otherwise.
pub(crate) fn token_may_travel(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    cfg!(any(test, feature = "test-support"))
        && (url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:"))
}

/// gitoxide's HTTPS client is built without a TLS provider of its own.
pub(super) fn ensure_tls_provider() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        // Err means another part of the process installed one first, which serves too.
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Stops the blocking clone when the future that started it is dropped.
pub(super) struct StopOnDrop(pub(super) Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Clone `job` and report on `progress`. On any error nothing is left behind: not the clone, not
/// the hidden working folder, and not a folder this call made for the destination (the saved
/// workspace folder is the one exception: see [`CloneJob::keep_parent`]).
pub async fn clone_repo(job: CloneJob, progress: CloneProgress) -> Result<Cloned, CloneError> {
    // The address the clone runs against carries no credentials, by construction: a remote with
    // a user name or password in it is refused before anything is made.
    let authority_end = job.remote_url.find("://").map_or(0, |i| i + 3);
    let authority = job.remote_url[authority_end..]
        .split('/')
        .next()
        .unwrap_or("");
    if authority.contains('@') {
        return Err(CloneError::Local(
            "the repository address holds a user name, which is never used".to_string(),
        ));
    }
    let mut made = Vec::new();
    if !job.parent.is_dir() {
        if !job.create_parent {
            return Err(CloneError::ParentMissing(job.parent.clone()));
        }
        made = make_folders(&job.parent).map_err(|e| local(&e, job.token.as_ref()))?;
    }
    let keep_parent = job.keep_parent;
    let result = clone_in(job, progress).await;
    if result.is_err() && !keep_parent {
        for folder in made.iter().rev() {
            // `remove_dir` only removes an empty folder: never anything the operator put there.
            let _ = std::fs::remove_dir(folder);
        }
    }
    result
}

/// Make `path` and every missing folder above it, returning the ones made (outermost first).
fn make_folders(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut missing = Vec::new();
    let mut at = Some(path);
    while let Some(folder) = at {
        if folder.exists() {
            break;
        }
        missing.push(folder.to_path_buf());
        at = folder.parent();
    }
    missing.reverse();
    let mut made = Vec::new();
    for folder in &missing {
        if let Err(e) = std::fs::create_dir(folder) {
            for done in made.iter().rev() {
                let _ = std::fs::remove_dir(done);
            }
            return Err(e);
        }
        made.push(folder.clone());
    }
    Ok(made)
}

async fn clone_in(job: CloneJob, progress: CloneProgress) -> Result<Cloned, CloneError> {
    let full_name = job.repo.full_name();
    if !job.parent.is_dir() {
        return Err(CloneError::ParentMissing(job.parent.clone()));
    }
    let target = destination(&job.parent, &job.repo);
    // `symlink_metadata`: a broken link at the destination is still something that is there.
    if std::fs::symlink_metadata(&target).is_ok() {
        return Err(CloneError::TargetExists(target));
    }

    progress.enter(Stage::Contacting);
    let staging = tempfile::Builder::new()
        .prefix(".camerata-clone-")
        .tempdir_in(&job.parent)
        .map_err(|e| local(&e, job.token.as_ref()))?;
    let work = staging.path().join("repo");

    let url = job.remote_url.clone();
    let token = job.token.clone();
    let offered = if token_may_travel(&url) {
        token.clone()
    } else {
        None
    };
    let stop = Arc::new(AtomicBool::new(false));
    let _guard = StopOnDrop(Arc::clone(&stop));
    let (work_for_task, progress_for_task) = (work.clone(), progress.clone());
    // The blocking thread logs to the caller's subscriber, not to none.
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    let outcome = tokio::task::spawn_blocking(move || {
        ensure_tls_provider();
        tracing::dispatcher::with_default(&dispatch, || {
            clone_blocking(&url, &work_for_task, offered, &progress_for_task, &stop)
        })
    })
    .await
    .map_err(|e| join_failure(&e, job.token.as_ref()))?;

    let branch = match outcome {
        Ok(branch) => branch,
        Err(Failure::Empty) => return Err(CloneError::Empty { repo: full_name }),
        Err(Failure::Stopped) => return Err(CloneError::Stopped),
        Err(Failure::Text(text)) => {
            let text = scrub(&text, job.token.as_ref());
            tracing::warn!(repo = %full_name, detail = %text, "add by address: the clone failed");
            return Err(classify(&text, &full_name, job.token.is_some()));
        }
    };

    progress.enter(Stage::Finishing);
    if let Some(token) = job.token.as_ref() {
        if let Some(found) = find_token_in_git_folder(&work, token) {
            // Never kept: the whole staging folder goes with `staging`'s drop.
            tracing::error!(file = %found.display(), "add by address: the token reached the clone's folder; the clone was discarded");
            return Err(CloneError::Local(
                "the access token was found in the clone's own files, so the clone was discarded"
                    .to_string(),
            ));
        }
    }
    move_into_place(&work, &target, job.token.as_ref())?;
    Ok(Cloned {
        repo: full_name,
        path: target,
        branch,
    })
}

/// The blocking step ended without an answer (it panicked, or the runtime is shutting down).
/// A panic's own message is part of the join error's text, so it is scrubbed like any other.
pub(super) fn join_failure(error: &tokio::task::JoinError, token: Option<&Token>) -> CloneError {
    CloneError::Local(scrub(&format!("the clone stopped: {error}"), token))
}

fn local(error: &std::io::Error, token: Option<&Token>) -> CloneError {
    CloneError::Local(scrub(&error.to_string(), token))
}

/// Move the finished clone to `target`. A destination that appeared meanwhile and holds anything
/// refuses the move (a directory is never replaced unless it is empty).
pub(super) fn move_into_place(
    work: &Path,
    target: &Path,
    token: Option<&Token>,
) -> Result<(), CloneError> {
    let owner_dir = target
        .parent()
        .ok_or_else(|| CloneError::Local("the destination has no parent folder".to_string()))?;
    let made_owner_dir = !owner_dir.exists();
    std::fs::create_dir_all(owner_dir).map_err(|e| local(&e, token))?;
    if std::fs::symlink_metadata(target).is_ok()
        && std::fs::read_dir(target).map_or(true, |mut d| d.next().is_some())
    {
        if made_owner_dir {
            let _ = std::fs::remove_dir(owner_dir);
        }
        return Err(CloneError::TargetExists(target.to_path_buf()));
    }
    if let Err(e) = std::fs::rename(work, target) {
        if made_owner_dir {
            let _ = std::fs::remove_dir(owner_dir);
        }
        // `rename` onto a folder that holds something fails: report it as what it is.
        return if std::fs::symlink_metadata(target).is_ok() {
            Err(CloneError::TargetExists(target.to_path_buf()))
        } else {
            Err(local(&e, token))
        };
    }
    Ok(())
}

/// What went wrong inside the blocking step.
enum Failure {
    /// The repository has no commits.
    Empty,
    /// The stop flag was set.
    Stopped,
    /// gitoxide's message chain, not yet scrubbed.
    Text(String),
}

fn text(e: impl std::fmt::Debug) -> Failure {
    Failure::Text(format!("{e:?}"))
}

/// Whether two addresses name one server: the same scheme, host and port. An address that cannot
/// be read is no server's.
fn same_server(a: &str, b: &str) -> bool {
    let server = |url: &str| {
        let url = gix::url::parse(gix::bstr::BStr::new(url)).ok()?;
        let host = url.host()?.to_ascii_lowercase();
        Some((url.scheme.clone(), host, url.port_or_default()))
    };
    server(a).is_some_and(|a| server(b) == Some(a))
}

/// The credentials GitHub asks for, from memory: the token as the password of
/// `x-access-token`. It answers the server of `remote_url` and no other, whatever sent the
/// request there: a rule in any git settings (`url.<base>.insteadOf`) or a redirect. Asked to store or erase what it was given, it does nothing, so no helper
/// and no file ever holds it.
pub(crate) fn credentials_from(
    token: Option<Token>,
    remote_url: &str,
) -> impl FnMut(
    gix::credentials::helper::Action,
) -> gix::Result<Option<gix::credentials::protocol::Outcome>> {
    let remote_url = remote_url.to_string();
    move |action| match action {
        gix::credentials::helper::Action::Get(context) => {
            let asked_by = context.url.as_ref().map(ToString::to_string);
            let may_have_it = asked_by.as_deref().is_some_and(|asked_by| {
                token_may_travel(asked_by) && same_server(asked_by, &remote_url)
            });
            if token.is_some() && !may_have_it {
                tracing::warn!(
                    "another server than the repository's asked for credentials: the token was \
                     not given to it"
                );
            }
            Ok(token.as_ref().filter(|_| may_have_it).map(|token| {
                gix::credentials::protocol::Outcome {
                    credentials: gix::sec::identity::Credentials::UsernamePassword {
                        username: "x-access-token".to_string(),
                        password: token.expose().to_string(),
                        oauth_refresh_token: None,
                    },
                    next: context.into(),
                }
            }))
        }
        gix::credentials::helper::Action::Store(_) | gix::credentials::helper::Action::Erase(_) => {
            Ok(None)
        }
    }
}

/// The clone: every branch, the whole history, the default branch checked out.
fn clone_blocking(
    url: &str,
    dir: &Path,
    token: Option<Token>,
    progress: &CloneProgress,
    stop: &AtomicBool,
) -> Result<String, Failure> {
    let dir = camerata_checks::repo_path::absolute_for_gix(dir).map_err(Failure::Text)?;
    let asked_for = url.to_string();
    let mut prepare = gix::clone::PrepareFetch::new(
        url,
        &dir,
        gix::create::Kind::WithWorktree,
        gix::create::Options::default(),
        gix::open::Options::default(),
    )
    .map_err(text)?
    .with_shallow(gix::remote::fetch::Shallow::NoChange)
    .configure_connection(move |connection| {
        connection.set_credentials(credentials_from(token.clone(), &asked_for));
        Ok(())
    });
    let (mut checkout, _) = prepare
        .fetch_then_checkout(progress.root(), stop)
        .map_err(|e| {
            if stop.load(Ordering::Relaxed) {
                Failure::Stopped
            } else {
                text(e)
            }
        })?;
    progress.enter(Stage::CheckingOut);
    let (cloned, _) = checkout.main_worktree(progress.root(), stop).map_err(|e| {
        if stop.load(Ordering::Relaxed) {
            Failure::Stopped
        } else {
            text(e)
        }
    })?;
    let recorded: Vec<String> = cloned
        .find_remote("origin")
        .map_err(text)?
        .refspecs(gix::remote::Direction::Fetch)
        .iter()
        .map(|spec| spec.to_ref().to_bstring().to_string())
        .collect();
    if recorded != [FULL_CLONE_REFSPEC] {
        return Err(Failure::Text(format!(
            "the clone recorded the fetch refspec {recorded:?}, not every branch"
        )));
    }
    match cloned.head_name().map_err(text)? {
        Some(name) if cloned.head_id().is_ok() => Ok(name.shorten().to_string()),
        _ => Err(Failure::Empty),
    }
}

/// What gitoxide's (scrubbed) message means for the operator.
fn classify(text: &str, repo: &str, had_token: bool) -> CloneError {
    let repo = repo.to_string();
    match classify_git_failure(text) {
        RefetchError::AuthFailed if had_token => CloneError::TokenRejected { repo },
        RefetchError::AuthFailed => CloneError::NoToken { repo },
        RefetchError::RepoNotFound => CloneError::NotFound { repo, had_token },
        RefetchError::Network(_) => CloneError::Network,
    }
}

/// The first file under `.git` (not the packed objects) that holds the token, if any.
pub(super) fn find_token_in_git_folder(work: &Path, token: &Token) -> Option<PathBuf> {
    let mut pending = vec![work.join(".git")];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                // Packed and loose objects are compressed data a URL cannot be hiding in.
                if path.file_name().is_some_and(|n| n == "objects") {
                    continue;
                }
                pending.push(path);
            } else if kind.is_file()
                && std::fs::read(&path).is_ok_and(|b| contains_token(&b, token))
            {
                return Some(path);
            }
        }
    }
    None
}
