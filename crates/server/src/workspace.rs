//! Local repo checkouts: the foundation for "run it locally before you push".
//!
//! Repo CONTENTS live on disk here (cloned), not in the project store — the project
//! store keeps only the configs + pointers. Each project's repos are cloned at
//! `<workspace_root>/<owner>/<repo>`. The governed fleet edits files in these working
//! copies on a branch; the developer runs/tests them locally; then an explicit
//! `ship` step pushes the branch and opens a PR. Nothing auto-merges.
//!
//! Git is driven by shelling out to the system `git` (the desktop dev tool assumes
//! git is installed, which gets the user's credentials/SSH config for free). The exception is
//! [`clone_or_pull`], the clone and update the readiness gate runs, and [`refresh_resolved`], the
//! update "Clone / update all repos" runs on a repository that is already linked (#1197): both
//! run in process (gitoxide) through [`update_existing_clone`] or the clone engine and hand the
//! token over in memory, so it is on no command line. The other network commands here (fetch /
//! push for a branch) inject the token via an `x-access-token` URL into the transient command,
//! and the persisted `origin` is the tokenless URL so the secret never lands in `.git/config` on
//! disk.

use camerata_process_tree::TreeCommand;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::add_by_url::address::GithubRepo;
use crate::add_by_url::clone::{clone_repo, CloneJob};
use crate::add_by_url::progress::CloneProgress;
use crate::add_by_url::token_guard::{scrub, Token};
use crate::add_by_url::update::{fetch_all_branches_reporting, FetchedBranches};

/// The state of one repo's local working copy, as the cockpit renders it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RepoCheckout {
    /// `owner/repo`.
    pub repo: String,
    /// Whether a local clone exists.
    pub cloned: bool,
    /// Absolute path to the working copy.
    pub path: String,
    /// Current checked-out branch (when cloned).
    pub branch: Option<String>,
    /// Whether the working tree has uncommitted changes.
    pub dirty: bool,
    /// Human-readable status / last error.
    pub detail: String,
}

impl RepoCheckout {
    fn not_cloned(root: &Path, repo: &str) -> Self {
        Self {
            repo: repo.to_string(),
            cloned: false,
            path: repo_dir(root, repo).to_string_lossy().into_owned(),
            branch: None,
            dirty: false,
            detail: "not cloned yet".to_string(),
        }
    }

    fn error(root: &Path, repo: &str, detail: String) -> Self {
        Self {
            repo: repo.to_string(),
            cloned: is_git_repo(&repo_dir(root, repo)),
            path: repo_dir(root, repo).to_string_lossy().into_owned(),
            branch: None,
            dirty: false,
            detail,
        }
    }
}

/// Local path for a repo: `<root>/<owner>/<repo>`. Only meaningful for a spec that passes
/// [`is_owner_repo_spec`]; [`resolve_repo_dir`] and [`clone_or_pull`] check that first.
pub fn repo_dir(root: &Path, repo: &str) -> PathBuf {
    root.join(repo)
}

/// True when `repo` is exactly `owner/repo`: two non-empty components of letters, digits, `-`,
/// `_` and `.`, neither of them `.` or `..`. Anything else could name a folder another repo also
/// uses (a bare `owner` is the parent of every one of that owner's checkouts, `owner/repo/x` sits
/// inside `owner/repo`) or one outside the workspace (`../x`), so it gets no checkout folder:
/// each repo, and so each client, keeps its own.
pub fn is_owner_repo_spec(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let component_ok = |c: &str| {
        !c.is_empty()
            && c != "."
            && c != ".."
            && c.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    };
    component_ok(owner) && component_ok(name)
}

/// True if `dir` holds a git working copy.
pub(crate) fn is_git_repo(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// The tokenless HTTPS remote (what we persist on disk).
pub(crate) fn clean_url(repo: &str) -> String {
    format!("https://github.com/{repo}.git")
}

/// The authenticated HTTPS remote — used ONLY for transient network commands, never
/// written into `.git/config`.
pub(crate) fn authed_url(repo: &str, token: &str) -> String {
    format!("https://x-access-token:{token}@github.com/{repo}.git")
}

/// Environment variables that point git at a repository, index, object store or configuration
/// other than the one in the working directory. A server started from a shell with one of them
/// set (a hook, a CI step, a developer's `GIT_DIR`) would otherwise read the wrong repository,
/// or none.
pub const REPO_REDIRECTING_VARS: [&str; 8] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES",
];

/// How much of the ambient git configuration environment a command keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitEnv {
    /// Reads of client code: every `GIT_CONFIG*` variable is removed, so no operator setting
    /// (`grep.column`, a diff driver, a textconv) can change what is read or how it is printed.
    Isolated,
    /// Everything else (clone, fetch, probes): the indexed `GIT_CONFIG_COUNT` / `_KEY_n` /
    /// `_VALUE_n` pairs stay, because the tests rewrite the authenticated remote with them so no
    /// network step leaves the machine. The other `GIT_CONFIG*` variables are removed.
    Network,
}

/// The ambient variable names to remove for `mode`, given the names present in the environment.
pub fn git_vars_to_remove(mode: GitEnv, ambient: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = REPO_REDIRECTING_VARS
        .iter()
        .map(|v| (*v).to_string())
        .collect();
    for name in ambient {
        if !name.starts_with("GIT_CONFIG") {
            continue;
        }
        let indexed = name == "GIT_CONFIG_COUNT"
            || name.starts_with("GIT_CONFIG_KEY_")
            || name.starts_with("GIT_CONFIG_VALUE_");
        if mode == GitEnv::Isolated || !indexed {
            out.push(name);
        }
    }
    out
}

/// Arguments that stop git running a command the repository's own configuration names when it
/// inspects the working tree. A checkout handed to Camerata (a client's folder, linked rather
/// than cloned) carries its own `.git/config`, and `core.fsmonitor` there is an executable git
/// runs on `git status` and other index refreshes. `log.showSignature` and
/// `merge.verifySignatures` start the signature program it names, on a log or a merge. Passed
/// before the subcommand on every git Camerata runs inside a checkout.
pub const GIT_NO_REPO_COMMANDS: [&str; 6] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "log.showSignature=false",
    "-c",
    "merge.verifySignatures=false",
];

/// THE ONE way this crate starts `git`: in `cwd`, with the repository-redirecting variables removed
/// ([`REPO_REDIRECTING_VARS`], and `GIT_CONFIG*` per [`GitEnv`]), without the filter commands the
/// repository's own configuration defines ([`crate::client_source::own_filters`]) and with
/// `GIT_OPTIONAL_LOCKS=0` so a read never takes the index lock. Every caller starts it through the
/// process tree (`output_tree`, #867), so a dropped future kills git and everything it started (a
/// remote helper, ssh, a credential helper, a hook) (ARCH-RESOURCE-LIFECYCLE-1).
pub fn git_command(cwd: Option<&Path>, mode: GitEnv) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(GIT_NO_REPO_COMMANDS);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    for name in git_vars_to_remove(mode, std::env::vars().map(|(k, _)| k)) {
        cmd.env_remove(name);
    }
    if let Some(dir) = cwd {
        for (arg, variable, value) in crate::client_source::own_filters::for_system_git(dir) {
            cmd.arg(arg).env(variable, value);
        }
    }
    camerata_api_types::claude_cli::scrub_credentials_env(cmd.as_std_mut());
    cmd.env("GIT_OPTIONAL_LOCKS", "0");
    #[cfg(test)]
    test_seams::on_command(&mut cmd, mode);
    cmd
}

/// Test seams of [`git_command`], all THREAD-LOCAL: a `#[tokio::test]` runs every future of its
/// test on its own thread, so a seam set by one test is invisible to every other test running in
/// parallel, and nothing here touches the process environment (which every spawned `git`, in
/// every test, inherits).
#[cfg(test)]
pub(crate) mod test_seams {
    use std::cell::{Cell, RefCell};

    use super::{Command, GitEnv};

    thread_local! {
        /// How many commands [`super::git_command`] has built on this thread.
        static BUILT: Cell<usize> = const { Cell::new(0) };
        /// `(from, to)` pairs rewritten for this thread's network git steps.
        static INSTEAD_OF: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
        /// Every command line (program, arguments) and every environment value set on a `git`
        /// started through [`super::git`] on this thread, as one text each.
        static STARTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    /// Remember what `cmd` was given, so a test can search it for a secret.
    pub(super) fn record(cmd: &std::process::Command) {
        let mut text = cmd.get_program().to_string_lossy().into_owned();
        for arg in cmd.get_args() {
            text.push(' ');
            text.push_str(&arg.to_string_lossy());
        }
        for (name, value) in cmd.get_envs() {
            if let Some(value) = value {
                text.push_str(&format!(
                    " {}={}",
                    name.to_string_lossy(),
                    value.to_string_lossy()
                ));
            }
        }
        STARTED.with(|s| s.borrow_mut().push(text));
    }

    /// Every `git` started through [`super::git`] on this thread so far: the program, its
    /// arguments and the environment values set on it.
    pub(crate) fn started_commands() -> Vec<String> {
        STARTED.with(|s| s.borrow().clone())
    }

    /// `url` as this thread's rewrite pairs map it: the first pair whose `from` it starts with
    /// is replaced by `to`. What a network step that runs in this process (the clone engine)
    /// uses, where the `git` steps use the same pairs as `url.<to>.insteadOf`.
    pub(crate) fn redirect(url: &str) -> String {
        INSTEAD_OF.with(|r| {
            r.borrow()
                .iter()
                .find_map(|(from, to)| {
                    url.strip_prefix(from.as_str())
                        .map(|rest| format!("{to}{rest}"))
                })
                .unwrap_or_else(|| url.to_string())
        })
    }

    /// Commands built on this thread so far.
    pub(crate) fn commands_built() -> usize {
        BUILT.with(Cell::get)
    }

    /// Rewrite every URL starting with `from` to start with `to` in THIS thread's network steps
    /// (the `url.<to>.insteadOf = <from>` setting, put on the command and not on the process), so
    /// a route that clones a GitHub URL reaches a local bare repository instead, offline. Undone
    /// when the guard drops.
    pub(crate) fn rewrite_remote(from: &str, to: &str) -> RewriteGuard {
        INSTEAD_OF.with(|r| {
            let mut pairs = r.borrow_mut();
            // One target per address: a later rewrite of the same address replaces the earlier.
            pairs.retain(|(f, _)| f != from);
            pairs.push((from.to_string(), to.to_string()));
        });
        RewriteGuard
    }

    /// Where this thread's rewrites send `address`, as git picks one: the longest that matches.
    pub(crate) fn answered_at(address: &str) -> Option<String> {
        INSTEAD_OF.with(|r| {
            r.borrow()
                .iter()
                .filter(|(from, _)| address.starts_with(from.as_str()))
                .max_by_key(|(from, _)| from.len())
                .map(|(from, to)| format!("{to}{}", &address[from.len()..]))
        })
    }

    pub(crate) struct RewriteGuard;

    impl Drop for RewriteGuard {
        fn drop(&mut self) {
            INSTEAD_OF.with(|r| r.borrow_mut().clear());
        }
    }

    pub(super) fn on_command(cmd: &mut Command, mode: GitEnv) {
        BUILT.with(|c| c.set(c.get() + 1));
        if mode != GitEnv::Network {
            return;
        }
        INSTEAD_OF.with(|r| {
            let pairs = r.borrow();
            if pairs.is_empty() {
                return;
            }
            cmd.env("GIT_CONFIG_COUNT", pairs.len().to_string());
            for (i, (from, to)) in pairs.iter().enumerate() {
                cmd.env(format!("GIT_CONFIG_KEY_{i}"), format!("url.{to}.insteadOf"));
                cmd.env(format!("GIT_CONFIG_VALUE_{i}"), from);
            }
        });
    }
}

/// Bounds how many `git` processes read client code at once (the symbol search and the object
/// reads behind source-file and finding-context). A viewer that fires searches faster than they
/// finish would otherwise start one process each. When no slot frees within `wait`, the caller
/// answers the shared `busy` outcome instead of queueing without limit.
#[derive(Debug)]
pub struct GitReadGate {
    slots: tokio::sync::Semaphore,
    wait: std::time::Duration,
}

impl GitReadGate {
    pub const fn new(permits: usize, wait: std::time::Duration) -> Self {
        Self {
            slots: tokio::sync::Semaphore::const_new(permits),
            wait,
        }
    }

    /// A slot, or `None` when none freed within the wait. Hold the permit for the process's life.
    pub async fn enter(&self) -> Option<tokio::sync::SemaphorePermit<'_>> {
        tokio::time::timeout(self.wait, self.slots.acquire())
            .await
            .ok()
            .and_then(Result::ok)
    }
}

/// The process-wide gate for reads of client code: 4 at once, 3 seconds to get a slot.
pub static GIT_READS: GitReadGate = GitReadGate::new(4, std::time::Duration::from_secs(3));

/// Run a git command (optionally in `cwd`) and capture its output.
pub(crate) async fn git(
    cwd: Option<&Path>,
    args: &[&str],
) -> std::io::Result<std::process::Output> {
    let mut cmd = git_command(cwd, GitEnv::Network);
    cmd.args(args);
    #[cfg(test)]
    test_seams::record(cmd.as_std());
    cmd.output_tree().await
}

pub(crate) fn stderr_of(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).trim().to_string()
}

/// Read the live status (branch + dirty) of a working copy — no network.
pub async fn checkout_status(root: &Path, repo: &str) -> RepoCheckout {
    let dir = repo_dir(root, repo);
    if !is_git_repo(&dir) {
        return RepoCheckout::not_cloned(root, repo);
    }
    let branch = git(Some(&dir), &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let dirty = git(Some(&dir), &["status", "--porcelain"])
        .await
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);
    let detail = match (&branch, dirty) {
        (Some(b), true) => format!("on {b} · uncommitted changes"),
        (Some(b), false) => format!("on {b} · clean"),
        (None, _) => "cloned".to_string(),
    };
    RepoCheckout {
        repo: repo.to_string(),
        cloned: true,
        path: dir.to_string_lossy().into_owned(),
        branch,
        dirty,
        detail,
    }
}

/// Override-aware checkout status (issue #33 / #38): resolve the repo's local folder via the
/// per-repo override first, falling back to `<workspace_root>/<owner>/<repo>`. A folder only counts
/// as `cloned` when it's a git checkout whose `origin` matches `owner/repo` — a git repo with the
/// WRONG origin is reported not-cloned with a clear reason. When it IS a matching checkout, the
/// live branch/dirty enrichment runs on the RESOLVED dir. When neither an override nor a workspace
/// root is available, the repo reports not-cloned with a helpful reason (no hard error).
///
/// This unifies the Workspace status path with the readiness-gate resolution primitives so a clone
/// living at a non-standard path (a flat `.../repo`, or the workspace folder itself) is recognized.
pub async fn checkout_status_resolved(
    override_path: Option<&str>,
    workspace_root: Option<&str>,
    repo: &str,
) -> RepoCheckout {
    let Some(dir) = resolve_repo_dir(override_path, workspace_root, repo) else {
        return RepoCheckout {
            repo: repo.to_string(),
            cloned: false,
            path: String::new(),
            branch: None,
            dirty: false,
            detail: "no local path set, link the repo's folder (or set a workspace root)"
                .to_string(),
        };
    };
    let path_str = dir.to_string_lossy().into_owned();

    if !is_git_repo(&dir) {
        return RepoCheckout {
            repo: repo.to_string(),
            cloned: false,
            path: path_str,
            branch: None,
            dirty: false,
            detail: "not cloned yet".to_string(),
        };
    }

    // A git folder with the WRONG origin must NOT count as cloned. A repo outside GitHub has no
    // GitHub origin to match: its folder counts when it is a git repository with no GitHub origin.
    let identity = if is_non_github_repo(repo) {
        non_github_folder_check(&dir)
            .await
            .map(|()| repo.to_string())
    } else {
        detect_remote_repo(&dir).await
    };
    match identity {
        Ok(found) if found.eq_ignore_ascii_case(repo.trim()) => {}
        Ok(found) => {
            return RepoCheckout {
                repo: repo.to_string(),
                cloned: false,
                path: path_str,
                branch: None,
                dirty: false,
                detail: format!("that folder is a different repo (origin: {found})"),
            };
        }
        Err(e) => {
            return RepoCheckout {
                repo: repo.to_string(),
                cloned: false,
                path: path_str,
                branch: None,
                dirty: false,
                detail: e,
            };
        }
    }

    // Matching git checkout — enrich with the live branch + dirty state on the RESOLVED dir.
    let branch = git(Some(&dir), &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let dirty = git(Some(&dir), &["status", "--porcelain"])
        .await
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);
    let detail = match (&branch, dirty) {
        (Some(b), true) => format!("on {b} · uncommitted changes"),
        (Some(b), false) => format!("on {b} · clean"),
        (None, _) => "cloned".to_string(),
    };
    RepoCheckout {
        repo: repo.to_string(),
        cloned: true,
        path: path_str,
        branch,
        dirty,
        detail,
    }
}

/// Clone the repo into the workspace, or fast-forward an existing clone. Returns the
/// resulting status.
///
/// The token never leaves memory (#1197). Both halves run in this process (gitoxide) against the
/// tokenless `https://github.com/<owner>/<repo>.git`, and the token is the answer to GitHub's
/// request for credentials, in the `Authorization` header of that request. It is not in a URL, a
/// command line, an environment variable, `.git/config` or a log line, and every message
/// returned from here is scrubbed of the token. See
/// [`crate::add_by_url::clone`] for the clone and [`crate::add_by_url::update`] for the fetch;
/// the local `git` programs started here (`merge --ff-only` and `merge-base --is-ancestor`) are
/// given no token.
pub async fn clone_or_pull(root: &Path, repo: &str, token: &str) -> RepoCheckout {
    // Belt-and-suspenders: a `repo` containing a NUL byte is never a real `owner/repo` — it
    // is the UI-internal single-repo sentinel (`"\u{0}__single_repo__"`) that leaked into an
    // emit path. Fail loud + safe here rather than shelling out to `git clone` and getting the
    // opaque "nul byte found in provided data" panic-message. The server-side `normalize_repos`
    // should have stripped it upstream; this is the last line of defence.
    if repo.contains('\0') {
        return RepoCheckout::error(
            root,
            repo,
            "invalid repo identifier (internal sentinel leaked) — reselect the rule".to_string(),
        );
    }
    // A repo outside GitHub has nothing to clone or pull from GitHub (and its name is not a
    // GitHub coordinate): say so without creating a folder.
    if let Err(e) = require_github_repo(repo) {
        return RepoCheckout {
            repo: repo.to_string(),
            cloned: false,
            path: String::new(),
            branch: None,
            dirty: false,
            detail: e.to_string(),
        };
    }
    let Some((owner, name)) = repo.split_once('/').filter(|_| is_owner_repo_spec(repo)) else {
        // Built directly, not through `RepoCheckout::error`, which would probe the folder the
        // bad spec names.
        return RepoCheckout {
            repo: repo.to_string(),
            cloned: false,
            path: String::new(),
            branch: None,
            dirty: false,
            detail: "invalid repo identifier: expected owner/repo, so each repo gets its own \
                     folder"
                .to_string(),
        };
    };
    let dir = repo_dir(root, repo);
    let secret = Token::new(token);
    let remote_url = github_remote_url(repo);

    if is_git_repo(&dir) {
        let failure = update_existing_clone(&dir, &remote_url, repo, secret.as_ref()).await;
        let mut status = checkout_status(root, repo).await;
        if let Some(why) = failure {
            status.detail = detail_not_updated(&status.detail, &why);
        }
        status.detail = scrub(&status.detail, secret.as_ref());
        return status;
    }

    let job = CloneJob {
        repo: GithubRepo {
            owner: owner.to_string(),
            name: name.to_string(),
        },
        remote_url,
        token: secret.clone(),
        parent: root.to_path_buf(),
        // The workspace folder is the operator's own setting; its owner folders are made here.
        create_parent: true,
        keep_parent: true,
    };
    match clone_repo(job, CloneProgress::new()).await {
        Ok(_) => checkout_status(root, repo).await,
        Err(e) => RepoCheckout::error(root, repo, scrub(&e.message(), secret.as_ref())),
    }
}

/// Bring the existing clone at `dir` up to date from GitHub with the token in memory only
/// (#1197): fetch in process against the tokenless `remote_url`, then fast-forward only (never
/// clobber local work; a dirty or diverged tree just stays as it is). `None` when the clone is now
/// current. `Some` is the sentence that says it was not updated and why (a fetch that failed or a
/// branch that could not move forward), so the caller's status line never says `clean` for it.
/// The one update path of [`clone_or_pull`] and [`refresh_resolved`].
async fn update_existing_clone(
    dir: &Path,
    remote_url: &str,
    repo: &str,
    secret: Option<&Token>,
) -> Option<String> {
    match fetch_all_branches_reporting(dir, repo, remote_url, secret).await {
        Err(why) => Some(why),
        Ok(branches) => match fast_forward_current_branch(dir, &branches).await {
            FastForwardOutcome::Updated => None,
            FastForwardOutcome::NotUpdated(reason) => Some(format!("not updated: {reason}")),
        },
    }
}

/// The tokenless address every network step of this module's clone and fetch runs against. A
/// test build maps it through the thread's rewrite pairs ([`test_seams::rewrite_remote`]) to a
/// remote the test serves, so nothing leaves the machine.
#[cfg(not(test))]
fn github_remote_url(repo: &str) -> String {
    clean_url(repo)
}

#[cfg(test)]
fn github_remote_url(repo: &str) -> String {
    test_seams::redirect(&clean_url(repo))
}

/// What moving the checked-out branch forward did, so the status line can say why it did not.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FastForwardOutcome {
    /// The branch is at its namesake on origin: moved forward or already there.
    Updated,
    /// The branch was left where it was; the sentence says why.
    NotUpdated(String),
}

/// Put `failure` in the status line without leaving `clean` in it: a clone that was not updated
/// is never reported as current.
fn detail_not_updated(current: &str, failure: &str) -> String {
    if let Some(prefix) = current.strip_suffix(" · clean") {
        format!("{prefix} · {failure}")
    } else {
        format!("{current} · {failure}")
    }
}

/// Move the checked-out branch forward to its namesake on `origin` when that is a fast-forward
/// (`git merge --ff-only`). Local only, given no token. Detached HEAD, an unreadable branch, a
/// branch the remote did not advertise in this fetch, a dirty tree and a diverged branch all leave
/// the folder as it is and return why. Divergence is decided by ancestry
/// (`git merge-base --is-ancestor`), never by searching git's message, which lists file paths. The
/// namesake is decided from `fetched` (what this fetch received), never from a leftover
/// `refs/remotes/origin/<branch>` (nothing prunes them).
async fn fast_forward_current_branch(dir: &Path, fetched: &FetchedBranches) -> FastForwardOutcome {
    let branch = git(Some(dir), &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|b| !b.is_empty());
    let Some(branch) = branch else {
        return FastForwardOutcome::NotUpdated(
            "the checked-out branch could not be read".to_string(),
        );
    };
    if branch == "HEAD" {
        return FastForwardOutcome::NotUpdated("HEAD is detached".to_string());
    }
    if !fetched.has_branch(&branch) {
        return FastForwardOutcome::NotUpdated(format!("origin has no branch {branch}"));
    }
    let remote_ref = format!("refs/remotes/origin/{branch}");
    // A linked folder brings its own programs. The update runs none of them.
    let merged = git_without_own_programs(dir, &["merge", "--ff-only", &remote_ref]).await;
    // A branch that cannot fast-forward (a dirty tree, a diverged branch) is left as it is: the
    // status line says it was not updated and why. The reason is logged too.
    match merged {
        Ok(out) if out.status.success() => FastForwardOutcome::Updated,
        Ok(out) => {
            let detail = scrub(&stderr_of(&out), None);
            // Never read divergence from git's message: it lists the paths it would overwrite, and
            // a path such as `docs/divergence.md` contains "diverg". Ask git about ancestry.
            let diverged = head_is_ancestor_of(dir, &remote_ref).await == Some(false);
            tracing::info!(
                branch = %branch,
                detail = %detail,
                "update from GitHub: the branch was not fast-forwarded"
            );
            FastForwardOutcome::NotUpdated(fast_forward_failure_reason(&branch, &detail, diverged))
        }
        Err(e) => {
            let detail = scrub(&e.to_string(), None);
            tracing::info!(
                branch = %branch,
                detail = %detail,
                "update from GitHub: the fast-forward could not start"
            );
            FastForwardOutcome::NotUpdated(format!("the fast-forward could not start: {detail}"))
        }
    }
}

/// Whether `HEAD` is an ancestor of `remote_ref` (`git merge-base --is-ancestor`): `Some(true)`
/// when it is (the remote is ahead), `Some(false)` when the two have diverged and `None` when git
/// could not answer.
async fn head_is_ancestor_of(dir: &Path, remote_ref: &str) -> Option<bool> {
    let out = git(
        Some(dir),
        &["merge-base", "--is-ancestor", "HEAD", remote_ref],
    )
    .await
    .ok()?;
    match out.status.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}

/// The plain sentence for a refused fast-forward, from git's own (already scrubbed) message and
/// the ancestry check. `stderr` is never searched for "diverg", because it lists file paths.
fn fast_forward_failure_reason(branch: &str, stderr: &str, diverged: bool) -> String {
    let lower = stderr.to_ascii_lowercase();
    if diverged || lower.contains("not possible to fast-forward") {
        return format!("local branch {branch} and origin/{branch} have diverged");
    }
    if lower.contains("local changes")
        || lower.contains("would be overwritten")
        || lower.contains("untracked working tree files")
    {
        return "the working tree has uncommitted changes".to_string();
    }
    let first = stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if first.is_empty() {
        format!("git could not fast-forward {branch}")
    } else {
        scrub(first, None)
    }
}

/// Refresh an ALREADY-RESOLVED repo checkout (an override path or the standard workspace layout
/// that already passed origin validation) by bringing its current branch up to date from GitHub.
/// Used by "Clone / update all repos" so a repo that's already linked/cloned actually gets
/// updated instead of just being re-reported as-is. The update is [`update_existing_clone`], the
/// same one the gate clone runs: in process, the token in memory only and on no command line
/// (#1197), fast-forward only so local work is never clobbered. A clone that was not updated (a
/// refused token, an unreachable host, a diverged or detached branch) says so and why in its
/// status line and is never reported as `clean`. Every sentence is scrubbed of the token.
pub async fn refresh_resolved(dir: &Path, repo: &str, token: &str) -> RepoCheckout {
    // Nothing to pull from GitHub for a repo outside it; report the folder as it stands.
    if let Err(e) = require_github_repo(repo) {
        return RepoCheckout {
            repo: repo.to_string(),
            cloned: is_git_repo(dir),
            path: dir.to_string_lossy().into_owned(),
            branch: None,
            dirty: false,
            detail: e.to_string(),
        };
    }
    let path_str = dir.to_string_lossy().into_owned();
    let secret = Token::new(token);
    let failure = update_existing_clone(dir, &github_remote_url(repo), repo, secret.as_ref()).await;
    let branch = git(Some(dir), &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let dirty = git(Some(dir), &["status", "--porcelain"])
        .await
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);
    let mut detail = match (&branch, dirty) {
        (Some(b), true) => format!("on {b} · uncommitted changes"),
        (Some(b), false) => format!("on {b} · clean"),
        (None, _) => "cloned".to_string(),
    };
    if let Some(why) = failure {
        detail = detail_not_updated(&detail, &why);
    }
    RepoCheckout {
        repo: repo.to_string(),
        cloned: true,
        path: path_str,
        branch,
        dirty,
        detail: scrub(&detail, secret.as_ref()),
    }
}

/// The owner segment of a repo that is NOT on GitHub (a local folder with no `origin`, or one on
/// another git host) added for an inspection. It cannot be a real github.com owner (GitHub
/// account names hold only letters, digits and hyphens, never an underscore), so no push, pull or
/// pull request aimed at such a name can ever reach someone else's GitHub repository.
pub const NON_GITHUB_OWNER: &str = "non_github";

/// True for a repo name made by [`detect_inspection_repo`] for a folder that is not on GitHub.
pub fn is_non_github_repo(repo: &str) -> bool {
    repo.split_once('/')
        .is_some_and(|(owner, _)| owner == NON_GITHUB_OWNER)
}

/// Refuse a GitHub-only operation (clone, fetch, pull, push, pull request) for a repo that is not
/// on GitHub. Inspection works on any local git folder; getting code back to a host stays
/// GitHub-only.
pub fn require_github_repo(repo: &str) -> anyhow::Result<()> {
    if is_non_github_repo(repo) {
        anyhow::bail!(
            "{repo} is not on GitHub, so it can be inspected but not pushed or opened as a pull request from here (push and pull requests work for GitHub repositories only)"
        );
    }
    Ok(())
}

/// Whether `dir` is the folder a `non_github/...` repo means: a git repository whose `origin` is
/// absent or on another host. A folder whose origin is a GitHub repo is that GitHub repo, not
/// this one, and a plain folder is not a repository at all.
async fn non_github_folder_check(dir: &Path) -> Result<(), String> {
    if !is_git_repo(dir) {
        return Err(format!(
            "{} is not a git repository (it has no .git folder)",
            dir.display()
        ));
    }
    match detect_origin(dir).await {
        Ok(found) => Err(format!(
            "that folder's origin is the GitHub repo {found}, so it is not a repo outside GitHub"
        )),
        Err(OriginError::NoRemote | OriginError::NotGithub { .. }) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// A repo name for a folder that is not on GitHub: `non_github/<name>`, where `<name>` is the
/// host path of its `origin` (`acme/api` on another host becomes `acme-api`) or, with no remote,
/// the folder's own name. Characters outside letters, digits, `-`, `_` and `.` become `-`.
fn non_github_name(origin: Option<&str>, folder: &Path) -> Option<String> {
    let from_origin = origin.and_then(|url| {
        let s = url.trim().trim_end_matches('/').trim_end_matches(".git");
        split_remote(s).map(|(_, path)| {
            path.split('/')
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("-")
        })
    });
    let raw = from_origin
        .filter(|n| !n.is_empty())
        .or_else(|| folder.file_name().map(|n| n.to_string_lossy().to_string()))?;
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = clean.trim_matches(|c| c == '-' || c == '.').to_string();
    if clean.is_empty() {
        return None;
    }
    let name = format!("{NON_GITHUB_OWNER}/{clean}");
    camerata_api_types::uow::validate_repo_name(&name).ok()?;
    Some(name)
}

/// What a folder chosen in the cockpit's "add a repo" step is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectionRepo {
    /// The repo's name: `owner/repo` for a GitHub origin, else a `non_github/...` name.
    pub name: String,
    /// The folder's `origin` is a GitHub repository.
    pub github: bool,
    /// Plain words about what is limited, for a repo not on GitHub.
    pub note: Option<String>,
}

/// Identify a local folder for an inspection. A GitHub `origin` gives its `owner/repo` as ever.
/// A git folder with no `origin`, or with one on another host, is accepted under a
/// `non_github/...` name ([`NON_GITHUB_OWNER`]) with a note that push and pull requests are
/// GitHub-only. A folder that is not a git repository, or where git itself fails, is refused as
/// before.
pub async fn detect_inspection_repo(path: &Path) -> Result<InspectionRepo, String> {
    match detect_origin(path).await {
        Ok(name) => Ok(InspectionRepo {
            name,
            github: true,
            note: None,
        }),
        Err(e @ (OriginError::NoRemote | OriginError::NotGithub { .. })) => {
            if !is_git_repo(path) {
                return Err(format!(
                    "{} is not a git repository (it has no .git folder)",
                    path.display()
                ));
            }
            let origin = match &e {
                OriginError::NotGithub { url } => Some(url.as_str()),
                _ => None,
            };
            let name = non_github_name(origin, path).ok_or_else(|| {
                format!("could not make a repository name from {}", path.display())
            })?;
            let note = match &e {
                OriginError::NotGithub { url } => format!(
                    "Its origin ({}) is not on GitHub. It can be inspected; push and pull requests work for GitHub repositories only.",
                    scrub_remote_url(url)
                ),
                _ => "It has no origin remote. It can be inspected; push and pull requests work for GitHub repositories only.".to_string(),
            };
            Ok(InspectionRepo {
                name,
                github: false,
                note: Some(note),
            })
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Read the GitHub `owner/repo` from a local git checkout's `origin` remote, so the UI
/// can let a developer NAVIGATE to a repo folder instead of typing `owner/repo`. Returns
/// a specific human error so the UI can tell the user exactly what went wrong.
pub async fn detect_remote_repo(path: &Path) -> Result<String, String> {
    detect_origin(path).await.map_err(|e| e.to_string())
}

/// Why a folder's `origin` could not be turned into a GitHub `owner/repo`. The `Display` text is
/// exactly the message [`detect_remote_repo`] has always returned; the variants exist so a caller
/// that must treat the cases differently (source deletion reports a stable refusal code for each)
/// does not have to pattern-match on prose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginError {
    /// `git` itself could not be run.
    GitUnavailable(String),
    /// The folder has no `origin` remote.
    NoRemote,
    /// `git` failed with its own message (not a repository, dubious ownership, ...).
    Git(String),
    /// The `origin` remote exists but is not a GitHub repository URL.
    NotGithub { url: String },
}

impl std::fmt::Display for OriginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OriginError::GitUnavailable(e) => {
                write!(
                    f,
                    "couldn't run `git` ({e}) — is git installed and on PATH?"
                )
            }
            OriginError::NoRemote => {
                write!(
                    f,
                    "that folder has no `origin` remote (is it cloned from GitHub?)"
                )
            }
            OriginError::Git(stderr) => write!(f, "{stderr}"),
            OriginError::NotGithub { url } => {
                write!(f, "the origin remote isn't a GitHub URL: {url}")
            }
        }
    }
}

/// The GitHub `owner/repo` of a local checkout's `origin` remote, with a typed reason on
/// failure. [`detect_remote_repo`] is this with the error rendered to its message.
pub async fn detect_origin(path: &Path) -> Result<String, OriginError> {
    // Read in process through gitoxide, so no system git is needed (#587).
    let dir = path.to_path_buf();
    tokio::task::spawn_blocking(move || detect_origin_blocking(&dir))
        .await
        .map_err(|e| {
            OriginError::Git(format!(
                "the origin read stopped: {}",
                crate::crash_text::of_join(&e)
            ))
        })?
}

/// [`detect_origin`] on the calling thread, for a caller that is not async.
pub fn detect_origin_blocking(path: &Path) -> Result<String, OriginError> {
    let url = crate::client_source::git::origin_url_blocking(path)
        .map_err(OriginError::Git)?
        .ok_or(OriginError::NoRemote)?;
    parse_owner_repo(&url).ok_or_else(|| OriginError::NotGithub {
        url: url.trim().to_string(),
    })
}

/// Whether the repository whose root is `root` is `repo` by its origin (#834): for a GitHub repo
/// the origin names it, for a `non_github/...` repo the origin is absent or on another host. `Err`
/// says why not, in the words repo health has always used: "that folder is a different repo
/// (origin: X)", or why the origin could not be read. A folder inside a different repository is
/// then named as that, never offered that repository's root as the fix.
pub fn root_is_repo_blocking(root: &Path, repo: &str) -> Result<(), String> {
    let origin = detect_origin_blocking(root);
    if is_non_github_repo(repo) {
        return match origin {
            Ok(found) => Err(format!(
                "that folder's origin is the GitHub repo {found}, so it is not a repo outside GitHub"
            )),
            Err(OriginError::NoRemote | OriginError::NotGithub { .. }) => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    match origin {
        Ok(found) if found.eq_ignore_ascii_case(repo.trim()) => Ok(()),
        Ok(found) => Err(format!("that folder is a different repo (origin: {found})")),
        Err(e) => Err(e.to_string()),
    }
}

/// Whether a git remote URL's `origin` refers to the same GitHub repo as `owner/repo`.
///
/// Normalizes BOTH forms before comparing: `https://github.com/owner/repo(.git)(/)` and
/// `git@github.com:owner/repo(.git)`. The compare is case-insensitive on the whole
/// `owner/repo` (GitHub owners/repos are case-insensitive) and ignores a trailing `.git` /
/// trailing slash (both handled by [`parse_owner_repo`]). Returns `false` when `remote_url`
/// isn't a parseable GitHub URL. Pure — the "link existing clone" endpoint uses this to VALIDATE
/// a chosen folder's `origin` matches the project's stored identity before recording the override.
pub fn origin_matches_repo(remote_url: &str, repo: &str) -> bool {
    match parse_owner_repo(remote_url) {
        Some(found) => found.eq_ignore_ascii_case(repo.trim()),
        None => false,
    }
}

/// Validate that `path` is a local git clone whose `origin` remote matches the project's identity
/// for `repo` (`owner/repo`). Used by the "Select existing local clone" resolve path (ADR
/// `2026-07-01_project-readiness-gate`): the caller records the per-repo path override ONLY on
/// `Ok`. Returns a specific human error on a bad path / non-git folder / missing-or-mismatched
/// origin so the endpoint can surface exactly why the link was refused (nothing is recorded on
/// `Err`).
pub async fn validate_link_target(path: &Path, repo: &str) -> Result<(), String> {
    if is_non_github_repo(repo) {
        return non_github_folder_check(path).await;
    }
    if !is_git_repo(path) {
        return Err(format!(
            "{} is not a git clone (no .git), choose the folder that was cloned from GitHub",
            path.display()
        ));
    }
    // `detect_remote_repo` reads `origin` and returns the parsed `owner/repo`, or a human error.
    let found = detect_remote_repo(path).await?;
    if found.eq_ignore_ascii_case(repo.trim()) {
        Ok(())
    } else {
        Err(format!(
            "that folder's origin is {found}, not {repo}, pick the clone of {repo}"
        ))
    }
}

/// A remote URL with any embedded credentials removed, safe to store in a record.
///
/// `http(s)://user:token@host/...` and `http(s)://token@host/...` lose their userinfo (a hand-made
/// clone commonly carries a personal access token there). An ssh user (`ssh://git@host/...`,
/// `git@host:o/r`) is a login name, not a secret, so ssh-style remotes are returned unchanged.
/// Surrounding whitespace is trimmed.
pub fn scrub_remote_url(url: &str) -> String {
    let url = url.trim();
    for scheme in ["https://", "http://"] {
        let Some(rest) = url
            .get(..scheme.len())
            .filter(|s| s.eq_ignore_ascii_case(scheme))
            .map(|_| &url[scheme.len()..])
        else {
            continue;
        };
        let authority_end = rest.find('/').unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(authority_end);
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        return format!("{}{host}{tail}", &url[..scheme.len()]);
    }
    url.to_string()
}

/// Split a git remote URL into its `(host, path)`, for the forms git itself accepts: a
/// scheme URL (`https://[userinfo@]host[:port]/path`, `ssh://git@host/path`), the scp-like form
/// (`[user@]host:path`), and a bare `host/path`. Userinfo and port are dropped from the host.
fn split_remote(url: &str) -> Option<(&str, &str)> {
    if let Some((_, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = host_port.split(':').next().unwrap_or(host_port);
        return Some((host, path));
    }
    if let Some((left, path)) = url.split_once(':') {
        // scp-like: `[user@]host:path`
        let host = left.rsplit_once('@').map_or(left, |(_, h)| h);
        return Some((host, path));
    }
    url.split_once('/')
}

/// Parse `owner/repo` from a GitHub remote URL (https or ssh form), tolerant of a
/// trailing `.git`, a trailing slash and extra path segments.
///
/// The HOST must be exactly `github.com` (case-insensitive). Source deletion trusts this
/// function to decide whether a folder is the project's repository, so a lookalike such as
/// `notgithub.com` or `github.com.evil.example` must never parse as a GitHub identity.
fn parse_owner_repo(url: &str) -> Option<String> {
    let s = url.trim().trim_end_matches('/').trim_end_matches(".git");
    let (host, path) = split_remote(s)?;
    if !host.eq_ignore_ascii_case("github.com") {
        return None;
    }
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 {
        Some(format!("{}/{}", parts[0], parts[1]))
    } else {
        None
    }
}

/// Resolve a repo's local folder (local-first, issue #33): a machine-local per-repo override
/// path wins; otherwise fall back to the `<workspace_root>/<owner>/<repo>` convention. None
/// when neither is available (no override and no workspace root) — that repo is unresolved.
///
/// `None` as well when `repo` is not an `OWNER/REPO` coordinate
/// ([`camerata_api_types::uow::validate_repo_name`]): the repository name becomes a path under
/// the workspace root, so `../../other` and the like never reach `join`.
pub fn resolve_repo_dir(
    override_path: Option<&str>,
    workspace_root: Option<&str>,
    repo: &str,
) -> Option<PathBuf> {
    camerata_api_types::uow::validate_repo_name(repo).ok()?;
    if let Some(p) = override_path.filter(|p| !p.trim().is_empty()) {
        return Some(PathBuf::from(p));
    }
    if !is_owner_repo_spec(repo) {
        return None;
    }
    workspace_root
        .filter(|r| !r.trim().is_empty())
        .map(|root| repo_dir(Path::new(root), repo))
}

/// One repo's local-path resolution status for the health check (issue #33).
#[derive(serde::Serialize)]
pub struct RepoResolution {
    pub repo: String,
    /// The resolved local folder, if any was determined.
    pub path: Option<String>,
    /// True only when `path` is a git checkout whose `origin` matches `repo`.
    pub resolved: bool,
    /// Human reason when not resolved (no path / not a checkout / wrong origin).
    pub reason: String,
    /// The source was deleted on purpose (client source deletion) and has not been fetched back.
    /// `repo_resolution` only looks at the filesystem and never sets this; the server fills it
    /// from the deletion records (`client_source::resolution`). Such a repo has nothing to link.
    #[serde(default)]
    pub source_deleted: bool,
    /// RFC3339 time of that deletion, when `source_deleted`.
    #[serde(default)]
    pub deleted_at: Option<String>,
    /// Why the repo needs attention, when it has a code: `not_repo_root`
    /// ([`crate::repo_path_rule::NOT_REPO_ROOT`]) for a saved folder inside its repository (#834).
    #[serde(default)]
    pub code: Option<String>,
    /// The repository's own folder, when the saved folder `path` is inside it and not its root.
    #[serde(default)]
    pub root: Option<String>,
}

impl RepoResolution {
    /// A filesystem-only resolution: not deleted (the records are consulted separately).
    fn on_disk(repo: &str, path: Option<String>, resolved: bool, reason: String) -> Self {
        Self {
            repo: repo.to_string(),
            path,
            resolved,
            reason,
            source_deleted: false,
            deleted_at: None,
            code: None,
            root: None,
        }
    }

    /// A saved folder `path` that is inside the repository at `root`, not its root (#834): it
    /// needs attention, naming the root.
    fn not_root(repo: &str, path: String, root: &Path) -> Self {
        let reason = format!(
            "the saved folder {}.",
            crate::repo_path_rule::not_root_reason(Path::new(&path), root)
        );
        Self {
            code: Some(crate::repo_path_rule::NOT_REPO_ROOT.to_string()),
            root: Some(root.to_string_lossy().into_owned()),
            ..Self::on_disk(repo, Some(path), false, reason)
        }
    }
}

/// Resolve + validate one repo against the local filesystem: is there a folder, is it a git
/// checkout, and does its `origin` remote match `owner/repo`? Pure of side effects.
pub async fn repo_resolution(
    override_path: Option<&str>,
    workspace_root: Option<&str>,
    repo: &str,
) -> RepoResolution {
    let Some(dir) = resolve_repo_dir(override_path, workspace_root, repo) else {
        return RepoResolution::on_disk(
            repo,
            None,
            false,
            "no local path set, choose the repo's folder (or set a workspace root)".to_string(),
        );
    };
    let path_str = dir.to_string_lossy().into_owned();
    // #834: a saved folder inside its repository (saved before #788 refused one) reads through git
    // as the whole repository, so it would pass the origin check below. It needs attention,
    // naming the root; a check that cannot run leaves it unresolved with the reason.
    let saved = override_path.is_some_and(|p| !p.trim().is_empty());
    if saved && dir.is_dir() {
        match crate::repo_path_rule::enclosing_root(&dir).await {
            Ok(None) => {}
            Ok(Some(root)) => {
                // Only a root that is this repository is offered as the fix; a folder inside a
                // different repository keeps the different-repo reason.
                let (at, name) = (root.clone(), repo.to_string());
                let same = tokio::task::spawn_blocking(move || root_is_repo_blocking(&at, &name))
                    .await
                    .unwrap_or_else(|e| {
                        Err(format!(
                            "the origin read stopped: {}",
                            crate::crash_text::of_join(&e)
                        ))
                    });
                return match same {
                    Ok(()) => RepoResolution::not_root(repo, path_str, &root),
                    Err(why) => RepoResolution::on_disk(repo, Some(path_str), false, why),
                };
            }
            Err(why) => return RepoResolution::on_disk(repo, Some(path_str), false, why),
        }
    }
    // A repo outside GitHub has no GitHub identity to compare: its folder resolves when it is a
    // git repository whose origin is absent or on another host.
    if is_non_github_repo(repo) {
        return match non_github_folder_check(&dir).await {
            Ok(()) => RepoResolution::on_disk(repo, Some(path_str), true, String::new()),
            Err(why) => RepoResolution::on_disk(repo, Some(path_str), false, why),
        };
    }
    // `detect_remote_repo` returns the already-parsed `owner/repo` string (from the origin
    // URL). Compare case-insensitively so a clone whose origin casing differs from the stored
    // project identity (e.g. stored `Owner/Repo`, origin `owner/repo`) still resolves as
    // expected — matching the same invariant enforced by `validate_link_target`.
    match detect_remote_repo(&dir).await {
        Ok(found) if found.eq_ignore_ascii_case(repo.trim()) => {
            RepoResolution::on_disk(repo, Some(path_str), true, String::new())
        }
        Ok(found) => RepoResolution::on_disk(
            repo,
            Some(path_str),
            false,
            format!("that folder is a different repo (origin: {found})"),
        ),
        Err(e) => RepoResolution::on_disk(repo, Some(path_str), false, e),
    }
}

/// Create (or switch to) a working branch in the local clone. Used when the fleet
/// starts code work so edits land on a branch, not the default.
pub async fn create_branch(root: &Path, repo: &str, branch: &str) -> anyhow::Result<()> {
    let dir = repo_dir(root, repo);
    if !is_git_repo(&dir) {
        anyhow::bail!("{repo} is not cloned yet");
    }
    // Create the branch; if it already exists, just switch to it.
    let created = git(Some(&dir), &["checkout", "-b", branch]).await?;
    if created.status.success() {
        return Ok(());
    }
    let switched = git(Some(&dir), &["checkout", branch]).await?;
    if switched.status.success() {
        return Ok(());
    }
    anyhow::bail!("git checkout {branch}: {}", stderr_of(&switched))
}

/// Apply governance files onto a branch in the repo's LOCAL clone AND push that branch to
/// origin — WITHOUT opening a PR. The architect can then edit the working copy freely before
/// opening the PR (a separate step). The branch therefore exists in BOTH places.
///
/// Steps: ensure the clone exists (clone if missing) → create/switch to `branch` →
/// write each `(path, content)` file → `git add -A` → commit (tolerating "nothing to
/// commit" on a re-apply) → push the branch with the authenticated URL (token stays out of
/// config). Returns the local working-copy path.
#[allow(clippy::too_many_arguments)]
pub async fn apply_local_and_push(
    projects: &crate::project::ProjectStore,
    dir: &Path,
    repo: &str,
    clone_root: Option<&Path>,
    branch: &str,
    files: &[(String, String)],
    commit_msg: &str,
    token: &str,
) -> anyhow::Result<String> {
    // Back-compat wrapper for callers (onboarding) that always want branch + commit + push.
    apply_local(
        projects, dir, repo, clone_root, branch, files, commit_msg, token, true, true,
    )
    .await
}

/// [`git`] for a step that writes in a folder that may be a client's: the hooks do not run, and a
/// commit is not signed when the repository's own configuration chooses the signing program. A
/// signing program the operator set up for the whole machine is still used.
async fn git_without_own_programs(
    dir: &Path,
    args: &[&str],
) -> std::io::Result<std::process::Output> {
    let (off, _) = own_programs_off(dir).await?;
    git_command(Some(dir), GitEnv::Network)
        .args(off)
        .args(args)
        .output_tree()
        .await
}

/// The settings that switch off, for a git command in `dir`, the programs its own configuration
/// names, and the names of the settings that configuration holds. `Err` when the folder keeps its
/// files elsewhere.
async fn own_programs_off(dir: &Path) -> std::io::Result<(Vec<&'static str>, Vec<String>)> {
    let own = own_settings(dir).await?;
    if own.iter().any(|name| name == "core.worktree") {
        files_are_in(dir).await?;
    }
    let mut off = vec!["-c", "core.hooksPath=/dev/null"];
    if own.iter().any(|name| name.starts_with("gpg.")) {
        off.extend(["-c", "commit.gpgSign=false"]);
    }
    // The clean-up git starts after a step asks this program what to keep.
    if own.iter().any(|name| name == "gc.recentobjectshook") {
        off.extend(["-c", "maintenance.auto=false"]);
    }
    Ok((off, own))
}

/// The names of the settings the repository's own configuration holds: its `config`, its
/// `config.worktree` and every file those include. Git writes the section and the last part of a
/// name in lower case.
async fn own_settings(dir: &Path) -> std::io::Result<Vec<String>> {
    let out = git(
        Some(dir),
        &[
            "config",
            "--list",
            "--name-only",
            "--show-scope",
            "--includes",
            "-z",
        ],
    )
    .await?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!(
            "the folder's git configuration could not be read: {}",
            stderr_of(&out)
        )));
    }
    let listed = String::from_utf8_lossy(&out.stdout);
    let mut fields = listed.split('\0');
    let mut own = Vec::new();
    while let (Some(scope), Some(name)) = (fields.next(), fields.next()) {
        if matches!(scope, "local" | "worktree") {
            own.push(name.to_string());
        }
    }
    Ok(own)
}

/// `Ok` when git would write the files of the repository at `dir` into `dir`. A repository's own
/// `core.worktree` can name any folder of the machine.
async fn files_are_in(dir: &Path) -> std::io::Result<()> {
    let out = git(Some(dir), &["rev-parse", "--show-toplevel"]).await?;
    let top = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let same = matches!(
        (std::fs::canonicalize(&top), std::fs::canonicalize(dir)),
        (Ok(top), Ok(dir)) if top == dir
    );
    if out.status.success() && same {
        return Ok(());
    }
    Err(std::io::Error::other(
        "the folder's own git configuration (core.worktree) keeps its files in another folder, so \
         the step was not run",
    ))
}

/// Settings for a step that talks to the remote. No sign-in program, no push signing, no program
/// that lists a borrowed object store, no submodule (git runs those with their own configuration
/// and hooks) and no second download address. The address carries all the sign-in a step needs.
const NETWORK_STEP_SETTINGS: [&str; 18] = [
    "-c",
    "credential.helper=",
    "-c",
    "core.askPass=",
    "-c",
    "core.sshCommand=ssh",
    "-c",
    "push.gpgSign=false",
    "-c",
    "core.alternateRefsCommand=",
    "-c",
    "fetch.recurseSubmodules=false",
    "-c",
    "submodule.recurse=false",
    "-c",
    "push.recurseSubmodules=no",
    "-c",
    "fetch.bundleURI=",
];

/// The `http.*` settings a folder may bring: sizes, times and what is sent along. Any other
/// decides which server gets the sign-in or how it is checked.
const HARMLESS_HTTP_SETTINGS: [&str; 9] = [
    "extraheader",
    "lowspeedlimit",
    "lowspeedtime",
    "maxrequests",
    "minsessions",
    "noepsv",
    "postbuffer",
    "useragent",
    "version",
];

/// The first of `own` that decides how a connection is made.
fn own_connection_setting(own: &[String]) -> Option<&str> {
    own.iter().map(String::as_str).find(|name| {
        name.starts_with("http.")
            && name
                .rsplit('.')
                .next()
                .is_some_and(|last| !HARMLESS_HTTP_SETTINGS.contains(&last))
    })
}

/// The transports git may use in a network step, for the step's own address and for any other the
/// folder brings up. None of them starts a program the folder names.
pub(crate) const STEP_TRANSPORTS: &str = "https";

/// Where a step for `address` goes and the transports git may use for it: the address itself, by
/// [`STEP_TRANSPORTS`]. A test's remote is a folder or a local server.
fn network_target(address: &str) -> (String, &'static str) {
    #[cfg(test)]
    if let Some(to) = test_seams::answered_at(address) {
        return (to, "https:http:file");
    }
    (address.to_string(), STEP_TRANSPORTS)
}

/// A fetch, a pull or a push (`step`) with `address`, then `refs`: every step whose address holds
/// a sign-in goes through here. No program of the repository runs, the step goes to that address
/// and to no other, and the folder's log of ref changes records it by a fixed name: git would
/// otherwise write the step's arguments there, the address among them.
async fn git_network_step(
    dir: &Path,
    step: &[&str],
    address: &str,
    refs: &[&str],
) -> std::io::Result<std::process::Output> {
    let (off, own) = own_programs_off(dir).await?;
    if let Some(name) = own_connection_setting(&own) {
        return Err(std::io::Error::other(format!(
            "the folder's own git configuration sets {name}, which decides how the connection to \
             GitHub is made, so the step was not run. Remove it there, or set it in your own git \
             configuration (git config --global)."
        )));
    }
    let (target, transports) = network_target(address);
    let mut cmd = git_command(Some(dir), GitEnv::Network);
    cmd.args(off);
    // Git follows the longest rewrite rule that matches, and none is longer than the address.
    for rule in ["insteadOf", "pushInsteadOf"] {
        cmd.arg("-c").arg(format!("url.{target}.{rule}={address}"));
    }
    cmd.args(NETWORK_STEP_SETTINGS)
        .args(step)
        .arg(address)
        .args(refs)
        .env("GIT_ALLOW_PROTOCOL", transports)
        // A partial clone would fetch the objects it left out from a remote its configuration names.
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_REFLOG_ACTION", "camerata")
        .output_tree()
        .await
}

/// Create the Camerata-managed `branch` at HEAD and switch to it, or switch to it when it exists.
async fn create_managed_branch(dir: &Path, branch: &str) -> anyhow::Result<()> {
    let created = git_without_own_programs(dir, &["checkout", "-b", branch]).await?;
    if created.status.success() {
        return Ok(());
    }
    let switched = git_without_own_programs(dir, &["checkout", branch]).await?;
    if switched.status.success() {
        return Ok(());
    }
    anyhow::bail!("git checkout {branch}: {}", stderr_of(&switched))
}

/// Whether `full`, or a folder on the way to it from `root`, is a link: a write there would land
/// somewhere else, possibly outside the repository.
fn crosses_a_link(root: &Path, full: &Path) -> bool {
    full.ancestors()
        .take_while(|at| *at != root)
        .any(|at| std::fs::symlink_metadata(at).is_ok_and(|m| m.file_type().is_symlink()))
}

/// Apply governance files into the repo's LOCAL clone, with optional escalation. This is the
/// staged primitive behind the Rules-page "Emit rules locally" cascade (each level requires
/// the previous):
/// - `do_branch == false`: just WRITE the files into the working copy on the current branch
///   (no branch, no commit). The lightest "emit locally" — drops the files in for the architect
///   to review and commit themselves.
/// - `do_branch == true`: create/switch to `branch`, write the files, then stage + commit ONLY
///   those files onto that branch.
/// - `do_push == true` (requires `do_branch`): force-push that branch to origin.
///
/// Opening a PR is a further step the caller performs via [`open_branch_pr`]. Returns the local
/// working-copy path.
#[allow(clippy::too_many_arguments)]
pub async fn apply_local(
    projects: &crate::project::ProjectStore,
    dir: &Path,
    repo: &str,
    clone_root: Option<&Path>,
    branch: &str,
    files: &[(String, String)],
    commit_msg: &str,
    token: &str,
    do_branch: bool,
    do_push: bool,
) -> anyhow::Result<String> {
    // Belt-and-suspenders: a `repo` containing a NUL byte is never a real `owner/repo` — it is
    // the UI-internal single-repo sentinel (`"\u{0}__single_repo__"`) that leaked into the emit
    // path. Fail loud + safe here (a clear error) instead of shelling out to git and getting the
    // opaque "nul byte found in provided data" panic-message. `normalize_repos` strips it upstream.
    if repo.contains('\0') {
        anyhow::bail!("invalid repo identifier (internal sentinel leaked) — reselect the rule");
    }
    // #785: the push below is delivery; decide by the repository, before any local work.
    if do_push {
        crate::client_delivery::refuse_client_repo(projects, repo)?;
    }
    // The repo must be local. With a workspace root (`clone_root`), clone it into that root if
    // it isn't on disk yet. With a per-repo path override (`clone_root = None`), the folder must
    // already be a local clone — we never clone over an explicitly-chosen path.
    if !is_git_repo(dir) {
        match clone_root {
            Some(root) => {
                let res = clone_or_pull(root, repo, token).await;
                if !res.cloned {
                    anyhow::bail!("{repo}: {} (couldn't get a local clone to apply into)", res.detail);
                }
            }
            None => anyhow::bail!(
                "{repo}: {} isn't a local git clone — choose the repo's folder (repo health) or set a workspace folder.",
                dir.display()
            ),
        }
    }
    // Only switch to the managed branch when the caller wants the emit committed there. Without
    // it, the files land on whatever branch is currently checked out, uncommitted.
    if do_branch {
        // The folder may be a client's, so nothing it brings is started: not a hook, not the
        // signing program its configuration names.
        create_managed_branch(dir, branch).await?;
    }
    // Write the governance files into the working copy, creating parent dirs as needed.
    for (rel, content) in files {
        let full = dir.join(rel);
        if crosses_a_link(dir, &full) {
            anyhow::bail!(
                "{repo}: {rel} is a link in this repository, or is in a linked folder, so it was \
                 not written. Replace the link with a real file or folder and try again."
            );
        }
        if let Some(parent) = full.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| anyhow::anyhow!("create {}: {e}", parent.display()))?;
        }
        tokio::fs::write(&full, content)
            .await
            .map_err(|e| anyhow::anyhow!("write {}: {e}", full.display()))?;
    }
    if do_branch {
        // Stage + commit ONLY the governance files we just wrote. NEVER `git add -A` here: that
        // would sweep the architect's unrelated in-flight work (untracked or modified files already
        // in the clone) onto this Camerata-MANAGED branch and force-push it. We stage the exact
        // files by pathspec AND restrict the commit to the same pathspecs, so even pre-staged
        // unrelated changes are excluded. A no-op re-apply (identical files) leaves nothing to commit.
        let rels: Vec<&str> = files.iter().map(|(rel, _)| rel.as_str()).collect();
        let mut add_args: Vec<&str> = vec!["add", "--"];
        add_args.extend_from_slice(&rels);
        let add = git_without_own_programs(dir, &add_args).await?;
        if !add.status.success() {
            anyhow::bail!("git add: {}", stderr_of(&add));
        }
        let mut commit_args: Vec<&str> = vec!["commit", "-m", commit_msg, "--"];
        commit_args.extend_from_slice(&rels);
        let commit = git_without_own_programs(dir, &commit_args).await?;
        if !commit.status.success() {
            let err = stderr_of(&commit);
            let out = String::from_utf8_lossy(&commit.stdout);
            let nothing = err.contains("nothing to commit")
                || out.contains("nothing to commit")
                || err.contains("no changes added")
                || out.contains("no changes added");
            if !nothing {
                anyhow::bail!("git commit: {err}");
            }
        }
    }
    if do_push {
        #[cfg(test)]
        if let Some(e) = outbound::intercept("apply_local push", repo) {
            return Err(e);
        }
        // Push the branch to origin so it exists remotely too. FORCE the push: this is a
        // Camerata-MANAGED branch that Apply fully REGENERATES each run (the governance files are
        // rewritten from the current ruleset). Re-applying — especially after re-cloning/re-
        // onboarding a repo — creates a fresh local branch whose history doesn't descend from the
        // stale remote one left by a prior Apply, so an ordinary push is rejected non-fast-forward.
        // Force-pushing makes origin mirror the freshly regenerated branch, which is exactly the
        // intent. It only ever touches `camerata/onboard-governance`, never the repo's own branches.
        let push = git_network_step(
            dir,
            &["push", "--force"],
            &authed_url(repo, token),
            &[branch],
        )
        .await?;
        if !push.status.success() {
            anyhow::bail!("git push {branch}: {}", stderr_of(&push));
        }
        // The branch follows its namesake on origin. `--set-upstream` would record the address
        // of the push instead.
        for (key, value) in [
            ("remote", "origin".to_string()),
            ("merge", format!("refs/heads/{branch}")),
        ] {
            let set = git(
                Some(dir),
                &["config", &format!("branch.{branch}.{key}"), &value],
            )
            .await?;
            if !set.status.success() {
                anyhow::bail!("git config branch.{branch}.{key}: {}", stderr_of(&set));
            }
        }
    }
    Ok(dir.to_string_lossy().into_owned())
}

// ── Per-UoW git worktrees (issue: per-UoW worktrees + PR lifecycle, Decision 1) ──
//
// Two Units of Work on the SAME repo can't both check out their branch in the one
// shared clone — git refuses ("branch is already checked out"). The fix is git
// worktrees: a repo's shared clone keeps the `.git` object store, and each UoW gets
// its OWN working tree off it, checked out on the UoW's branch. N branches checked
// out at once, one object store.
//
// Invariant: a branch can be checked out in only ONE worktree, so each UoW MUST have
// a distinct branch (already true — UoW branches are keyed by story). If two UoWs ever
// shared a branch they would, by definition, share a worktree — `ensure_uow_worktree`
// returns the existing worktree for a branch rather than erroring, so that degenerate
// case degrades to "they collaborate in one tree" instead of failing.

/// The directory that holds a repo's per-UoW worktrees, nested under the shared clone:
/// `<clone>/.camerata-worktrees`. One subdir per UoW branch lives here.
fn worktrees_root(clone: &Path) -> PathBuf {
    clone.join(".camerata-worktrees")
}

/// Canonicalize `p` for a STABLE worktree identity, falling back to `p` unchanged if the
/// path can't be canonicalized (e.g. it doesn't exist yet). `git worktree list` reports
/// fully-resolved paths (e.g. macOS `/var` → `/private/var`); a freshly-constructed
/// `<clone>/.camerata-worktrees/<branch>` is NOT resolved. Canonicalizing both sides means
/// the path returned for a brand-new worktree string-matches the one `git worktree list`
/// reports on the next resolve — so reuse is idempotent and callers get one stable identity.
fn canonical_or_self(p: PathBuf) -> PathBuf {
    std::fs::canonicalize(&p).unwrap_or(p)
}

/// Sanitize a git branch name into a single safe directory segment. Branch names may
/// contain `/` (e.g. `camerata/story-7`) and other path-hostile characters; encode them
/// so the result is one flat, collision-resistant segment. `/` → `__`, and any char that
/// isn't alphanumeric / `.` / `-` / `_` → `-`. Distinct branches map to distinct dirs
/// for the inputs Camerata produces (branch names are slug-like).
pub fn sanitize_branch_segment(branch: &str) -> String {
    let mut out = String::with_capacity(branch.len());
    for c in branch.chars() {
        match c {
            '/' => out.push_str("__"),
            c if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' => out.push(c),
            _ => out.push('-'),
        }
    }
    if out.is_empty() {
        out.push_str("uow");
    }
    out
}

/// The directory where `branch`'s worktree lives: `<clone>/.camerata-worktrees/<segment>`.
///
/// Fails closed. The branch must pass [`camerata_api_types::uow::validate_branch_name`], and
/// its directory segment must be exactly one plain path component, so a name such as `.` or
/// `..` can never resolve to the worktrees root or to a parent of it.
fn worktree_dir_for_branch(clone: &Path, branch: &str) -> anyhow::Result<PathBuf> {
    camerata_api_types::uow::validate_branch_name(branch).map_err(|e| anyhow::anyhow!(e))?;
    let segment = sanitize_branch_segment(branch);
    let mut parts = Path::new(&segment).components();
    let one_plain_component = matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(_)), None)
    );
    if !one_plain_component {
        anyhow::bail!("branch `{branch}` does not map to a single worktree directory");
    }
    Ok(worktrees_root(clone).join(segment))
}

/// Prove `dir` is a directory that lives strictly inside `clone`'s worktrees root, so it is
/// safe to remove or hand out as a worktree. Canonicalizes everything it compares, so `.`,
/// `..` and symlinks cannot get around it. Refuses when `dir` is the root itself, is a
/// symlink, resolves outside the root, or when the root itself resolves outside the clone.
/// Anything that cannot be resolved is refused too (fail closed).
///
/// Call this before ANY `remove_dir_all` of a worktree directory, and before reusing an
/// existing directory as a worktree.
fn ensure_inside_worktrees_root(clone: &Path, dir: &Path) -> anyhow::Result<()> {
    let resolve = |p: &Path, what: &str| {
        std::fs::canonicalize(p).map_err(|e| {
            anyhow::anyhow!(
                "cannot resolve the {what} `{}` ({e}); refusing",
                p.display()
            )
        })
    };
    let clone_real = resolve(clone, "clone")?;
    let root_real = resolve(&worktrees_root(clone), "worktrees root")?;
    if root_real == clone_real || !root_real.starts_with(&clone_real) {
        anyhow::bail!(
            "the worktrees root `{}` resolves outside the clone `{}`; refusing",
            root_real.display(),
            clone_real.display()
        );
    }
    let is_symlink = std::fs::symlink_metadata(dir)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if is_symlink {
        anyhow::bail!("`{}` is a symbolic link; refusing", dir.display());
    }
    let dir_real = resolve(dir, "worktree directory")?;
    if dir_real == root_real || !dir_real.starts_with(&root_real) {
        anyhow::bail!(
            "`{}` is not inside the worktrees root `{}`; refusing",
            dir_real.display(),
            root_real.display()
        );
    }
    Ok(())
}

/// Find the worktree path that currently has `branch` checked out, if any, by scanning
/// `git worktree list --porcelain`. Returns the absolute worktree path. This is how we
/// honor "a branch is already checked out elsewhere" gracefully: rather than letting
/// `git worktree add` error, we locate and reuse the existing worktree.
async fn worktree_for_branch(clone: &Path, branch: &str) -> Option<PathBuf> {
    let out = git(Some(clone), &["worktree", "list", "--porcelain"])
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // Porcelain output is paragraphs separated by blank lines; each has a `worktree <path>`
    // line and (when on a branch) a `branch refs/heads/<name>` line.
    let want = format!("refs/heads/{branch}");
    let mut current_path: Option<PathBuf> = None;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            current_path = Some(PathBuf::from(p.trim()));
        } else if let Some(b) = line.strip_prefix("branch ") {
            if b.trim() == want {
                return current_path.clone();
            }
        } else if line.trim().is_empty() {
            current_path = None;
        }
    }
    None
}

/// Ensure a per-UoW worktree for `branch` exists off the shared `clone`, checked out on
/// `branch`, and return its path. Idempotent + collision-safe:
///
/// - If `branch` is ALREADY checked out in some worktree (this one or any other), return
///   that existing path — never error-clobber. This covers both re-resolving the same UoW
///   (idempotent reuse) and the degenerate "two UoWs share a branch" case.
/// - Otherwise `git worktree add` a fresh worktree at `<clone>/.camerata-worktrees/<sani>`.
///   If the target dir already exists on disk but isn't a registered worktree (e.g. a stale
///   leftover after a prune), it is reused via `git worktree add` with the dir already there
///   only when it's a valid worktree; a stale non-worktree dir is removed first.
/// - The branch is created if it doesn't exist yet (`-b`), else checked out (`add <dir> <branch>`).
///
/// The `clone` must be an existing git checkout (the caller ensures the clone exists via the
/// normal clone path). Returns the worktree path on success.
pub async fn ensure_uow_worktree(clone: &Path, branch: &str) -> anyhow::Result<PathBuf> {
    if !is_git_repo(clone) {
        anyhow::bail!(
            "{}: not a git checkout — clone the repo before creating a UoW worktree",
            clone.display()
        );
    }

    // SECURITY: the branch becomes a directory name. Refuse anything that is not a real branch
    // name (`.`, `..`, `a/../b`, ...) before ANY git or filesystem call, and compute the
    // target directory through the one checked helper.
    let dir = worktree_dir_for_branch(clone, branch)?;

    // 0. Disk-headroom preflight guard (dogfood disk-safety, 2026-06-22): refuse to create
    //    another worktree when the disk is running low. Each worktree + shared target can consume
    //    significant space; this guard is the backstop that prevents filling the disk.
    ensure_disk_headroom(clone, disk_headroom_threshold_bytes())?;

    // 1. If the branch is already checked out anywhere, reuse that worktree (collision-safe,
    //    idempotent). This is the "already checked out elsewhere" graceful path.
    if let Some(existing) = worktree_for_branch(clone, branch).await {
        return Ok(canonical_or_self(existing));
    }

    // Anything already at the target path (a worktree, a stale leftover, or a symlink) must
    // be proven to live strictly inside the worktrees root BEFORE it is reused or deleted;
    // otherwise fail closed. (A path that does not exist yet has nothing to reuse or delete.)
    let occupied = dir.exists() || std::fs::symlink_metadata(&dir).is_ok();
    if occupied {
        ensure_inside_worktrees_root(clone, &dir)?;
    }

    // 2. If the target dir is itself an already-registered worktree (its branch may differ),
    //    just return it. (Branch match was handled above; this guards the path being live.)
    if is_git_repo(&dir) {
        return Ok(canonical_or_self(dir));
    }
    // A stale, non-worktree dir at the target path would make `git worktree add` fail; clear it
    // (containment was asserted above, so this can only remove a directory inside the root).
    if occupied {
        tokio::fs::remove_dir_all(&dir)
            .await
            .map_err(|e| anyhow::anyhow!("clear stale worktree dir {}: {e}", dir.display()))?;
    }
    if let Some(parent) = dir.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| anyhow::anyhow!("create worktrees dir {}: {e}", parent.display()))?;
    }

    let dir_str = dir.to_string_lossy().into_owned();

    // 3. Does the branch exist already? If so, check it out into the new worktree; otherwise
    //    create it (`-b`). A worktree can't check out a branch that's live elsewhere, but we
    //    already returned that case above.
    let branch_exists = git(
        Some(clone),
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .await
    .map(|o| o.status.success())
    .unwrap_or(false);

    let add = if branch_exists {
        git(Some(clone), &["worktree", "add", &dir_str, branch]).await?
    } else {
        git(Some(clone), &["worktree", "add", "-b", branch, &dir_str]).await?
    };

    if add.status.success() {
        return Ok(canonical_or_self(dir));
    }

    // Last-resort: a race may have created the worktree for this branch between our check and
    // the add (or the branch became live elsewhere). Re-scan and reuse if so, rather than error.
    if let Some(existing) = worktree_for_branch(clone, branch).await {
        return Ok(canonical_or_self(existing));
    }
    anyhow::bail!("git worktree add ({branch}): {}", stderr_of(&add))
}

/// Resolve the per-UoW working directory for `repo` on `branch`: the canonical place this
/// UoW's code lives in the repo. Resolves the shared clone via [`resolve_repo_dir`]
/// (override path wins, else `<workspace_root>/<owner>/<repo>`), then ensures + returns the
/// UoW's own worktree off it. `None` when the repo isn't resolved to a local clone (no
/// override and no workspace root) or the clone doesn't exist on disk yet — the caller
/// surfaces that exactly as it does for the shared clone.
///
/// This is the seam the dev run / update-branch / (Phase 2) ship+push run through, so two
/// same-repo UoWs operate in separate worktrees and never collide on a checkout.
pub async fn resolve_uow_worktree(
    override_path: Option<&str>,
    workspace_root: Option<&str>,
    repo: &str,
    branch: &str,
    project_repos: Option<&[String]>,
) -> Option<PathBuf> {
    // A repository outside the active project gets no worktree, whichever path asked for it
    // (run, multi-repo setup, Ship, PR flows): the same check as the run and the branch record.
    if !crate::run_target::repo_in_project(repo, project_repos) {
        return None;
    }
    let clone = resolve_repo_dir(override_path, workspace_root, repo)?;
    if !is_git_repo(&clone) {
        return None;
    }
    ensure_uow_worktree(&clone, branch).await.ok()
}

/// Remove a UoW's worktree (best-effort) — used when the UoW is signed off / torn down.
/// `git worktree remove --force` drops the working tree AND deregisters it (also handling a
/// dirty tree). Never fatal: a missing/already-removed worktree is fine. Also prunes stale
/// administrative entries afterward.
pub async fn remove_uow_worktree(clone: &Path, branch: &str) {
    if !is_git_repo(clone) {
        return;
    }
    // Prefer removing by the registered path (handles a branch checked out under a path that
    // doesn't match the sanitized name, e.g. a worktree created out-of-band).
    let path = match worktree_for_branch(clone, branch).await {
        Some(registered) => registered,
        // Not registered: the fallback path comes from the branch name, so it must be a real
        // branch name. Anything else has no worktree to tear down (fail closed, delete nothing).
        None => match worktree_dir_for_branch(clone, branch) {
            Ok(dir) => dir,
            Err(_) => return,
        },
    };
    let path_str = path.to_string_lossy().into_owned();
    let _ = git(Some(clone), &["worktree", "remove", "--force", &path_str]).await;
    // Belt-and-suspenders: if the dir lingers (e.g. it was never a registered worktree),
    // drop it from disk, then prune the admin records. Only a directory proven to be inside
    // the worktrees root is ever deleted this way.
    if path.exists() && ensure_inside_worktrees_root(clone, &path).is_ok() {
        let _ = tokio::fs::remove_dir_all(&path).await;
    }
    prune_worktrees(clone).await;

    // T2 (disk-buildup guardrail, docs/design/2026-07-27_build-artifact-janitor.md):
    // right after a worktree just stopped existing is the natural moment to check
    // whether the shared target has grown over its cap, gone stale, or is now
    // orphaned (no worktrees left for this clone at all) — see
    // `camerata_checks::janitor::should_prune_shared_target`. Best-effort: never
    // blocks or fails teardown; a blocking-fs call on a background async task is an
    // accepted tradeoff here, same as the rest of this module's sync `fs2`/`std::fs`
    // calls inside async fns.
    maybe_prune_shared_target(clone, "worktree-teardown").await;
}

/// T2 policy check + reclaim: prune `<clone>/.camerata-shared-target` when
/// [`camerata_checks::janitor::should_prune_shared_target`] fires (over the size
/// cap, stale, or this clone now has zero live worktrees). Honors `CAMERATA_JANITOR`
/// (`on` / `dry-run` / `off`). Best-effort and silent on any error — this is
/// maintenance housekeeping, never a hard dependency of the caller's own operation.
///
/// `pub(crate)` so the T3 startup sweep (`crate::lib`'s per-UoW worktree housekeeping
/// task) can apply the SAME policy on startup that [`remove_uow_worktree`] applies at
/// teardown, rather than duplicating the decision logic.
pub(crate) async fn maybe_prune_shared_target(clone: &Path, trigger: &str) {
    let mode = camerata_checks::janitor::janitor_mode();
    if mode == camerata_checks::janitor::JanitorMode::Off {
        return;
    }
    let shared = shared_target_dir(clone);
    if !shared.is_dir() {
        return;
    }
    let bytes = camerata_checks::janitor::dir_size(&shared);
    let max_bytes = camerata_checks::janitor::shared_target_max_bytes();
    let max_age = camerata_checks::janitor::artifact_max_age();
    let age = std::fs::metadata(&shared)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| m.elapsed().ok())
        .unwrap_or_default();
    let live = camerata_checks::janitor::has_live_worktrees(clone);

    if !camerata_checks::janitor::should_prune_shared_target(bytes, max_bytes, age, max_age, live) {
        return;
    }

    let dry_run = mode == camerata_checks::janitor::JanitorMode::DryRun;
    let outcome = camerata_checks::janitor::reclaim_dir(
        &shared,
        clone,
        &[],
        true,
        trigger,
        dry_run,
        |entry| {
            tracing::info!(
                path = %entry.path.display(),
                bytes = entry.bytes,
                trigger = %entry.trigger,
                dry_run = entry.dry_run,
                "janitor: T2 shared-target prune"
            );
        },
    );
    if let camerata_checks::janitor::ReclaimOutcome::Skipped { reason, .. } = outcome {
        tracing::debug!(clone = %clone.display(), %reason, "janitor: T2 shared-target prune skipped");
    }
}

/// `git worktree prune` on the shared clone: drop administrative records for worktrees whose
/// directories no longer exist (e.g. removed out-of-band, or a crashed run). Best-effort,
/// called on startup and after a remove. No-op when `clone` isn't a checkout.
pub async fn prune_worktrees(clone: &Path) {
    if !is_git_repo(clone) {
        return;
    }
    let _ = git(Some(clone), &["worktree", "prune"]).await;
}

// ── Shared Cargo target dir (dogfood disk-safety, 2026-06-22) ────────────────
//
// PROBLEM: Without a shared target, each UoW worktree's `cargo build / test / clippy`
// builds its OWN `target/` directory (~5 GB for this workspace). With several concurrent
// UoWs that multiplied to 115 GB across worktrees on the incident machine, filling the
// disk to 131 MB free and corrupting builds.
//
// SOLUTION: All of a repo's UoW worktrees share ONE `target/` directory: the
// `.camerata-shared-target/` sibling to `.camerata-worktrees/`, nested inside the shared
// clone. Per-repo (not global) because different repos cannot share a cargo target.
//
// CONCURRENCY TRADEOFF: Cargo file-locks `target/` during a build, so concurrent builds
// on the same repo SERIALIZE at the lock rather than running in parallel. This is the
// accepted tradeoff: correctness (no interleaved artifacts) over parallelism. Camerata's
// serial-by-default UoW execution means this rarely matters in practice; even when it
// does, waiting is far better than filling the disk.
//
// LOCATION: `<clone>/.camerata-shared-target` is outside every worktree root, so it
// never appears in any worktree's `git status`. It lives inside the clone directory
// (which Camerata manages), so it is cleaned up with the clone and never in the user's
// own repo. Do NOT add it to the user's `.gitignore` — it lives outside all worktree
// roots and is invisible to git.

/// Path of the shared Cargo target directory for a repo's clone.
///
/// All of a clone's UoW worktrees set `CARGO_TARGET_DIR` to this path so every
/// `cargo fmt / clippy / test` invocation writes into one shared artifact store
/// rather than a separate `target/` per worktree.
///
/// The directory is `<clone>/.camerata-shared-target` — a SIBLING of `.camerata-worktrees/`
/// inside the shared clone but OUTSIDE every individual worktree, so it is invisible to
/// `git status` in any worktree and never pollutes the user's repo.
pub fn shared_target_dir(clone: &Path) -> PathBuf {
    clone.join(".camerata-shared-target")
}

/// Ensure the shared Cargo target directory exists for `clone`, creating it if needed.
/// Best-effort: if creation fails the caller continues without the shared target (cargo
/// falls back to the default `<worktree>/target/` in that case).
pub async fn ensure_shared_target_dir(clone: &Path) -> PathBuf {
    let dir = shared_target_dir(clone);
    let _ = tokio::fs::create_dir_all(&dir).await;
    dir
}

// ── Disk-headroom preflight guard (dogfood disk-safety, 2026-06-22) ──────────
//
// A hard disk preflight guard that fires BEFORE creating a new worktree AND before
// starting a cargo build. This is the absolute backstop: even if the shared-target
// optimization fails (e.g. CARGO_TARGET_DIR not threaded correctly), the guard catches
// the disk running low before we make it worse.
//
// Threshold: 10 GB by default. Override with `CAMERATA_MIN_DISK_HEADROOM_GB` (integer).
// On failure the error message names the free / required amounts and suggests remediation
// (remove stale worktrees / shared target) so it surfaces actionably in the UI.

/// Minimum free disk bytes required before a worktree or build is allowed to proceed.
/// Default: 10 GiB. Override at runtime via `CAMERATA_MIN_DISK_HEADROOM_GB`.
pub const MIN_DISK_HEADROOM_BYTES: u64 = 10 * 1024 * 1024 * 1024;

/// Parse a GB value string into bytes, falling back to `default_bytes` on invalid input.
/// Exported for unit-tests — tests drive this pure function directly rather than
/// manipulating `CAMERATA_MIN_DISK_HEADROOM_GB` in a shared test process environment
/// (where parallel tests would race on the same env var).
pub fn parse_disk_headroom_gb(raw: Option<&str>, default_bytes: u64) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .map(|gb| gb * 1024 * 1024 * 1024)
        .unwrap_or(default_bytes)
}

/// Read the effective disk-headroom threshold in bytes: `CAMERATA_MIN_DISK_HEADROOM_GB`
/// env var (integer GiB) if set and valid, otherwise [`MIN_DISK_HEADROOM_BYTES`] (10 GiB).
pub fn disk_headroom_threshold_bytes() -> u64 {
    let raw = std::env::var("CAMERATA_MIN_DISK_HEADROOM_GB").ok();
    parse_disk_headroom_gb(raw.as_deref(), MIN_DISK_HEADROOM_BYTES)
}

/// Pure headroom test — separated from the real `fs2` call so the decision logic
/// can be unit-tested without disk access.
///
/// Returns `true` when `available >= min` (headroom is sufficient).
pub fn has_headroom(available: u64, min: u64) -> bool {
    available >= min
}

/// Query the available disk space at `path` using a single `statvfs` syscall.
///
/// Returns `None` when the path does not exist or the OS call fails (e.g. on
/// an unsupported platform). The caller should fail-open on `None` (let the
/// operation proceed) to avoid spurious blocks on platforms where the query
/// is unavailable.
pub fn available_disk_bytes(path: &Path) -> Option<u64> {
    // fs2::available_space is a single statvfs call — negligible overhead.
    fs2::available_space(path).ok()
}

/// Assert there is at least `min_bytes` of free disk space at `path` (this is called
/// with `path` == the CLONE root, i.e. [`ensure_uow_worktree`]'s `clone` argument).
///
/// T4 (disk-buildup guardrail, `docs/design/2026-07-27_build-artifact-janitor.md`):
/// on a headroom shortfall this now RECLAIMS `path`'s Zone-A scratch (orphaned
/// `.camerata-worktrees/*` entries, plus — as an emergency measure, since disk is
/// critically low right now — the whole `.camerata-shared-target`), RE-CHECKS, and
/// only bails if STILL short. The bail message reports what was reclaimed plus a
/// sized Zone-B inventory (this clone's OWN artifact dirs) with a named remedy —
/// Zone B is NEVER auto-deleted (see `camerata_checks::janitor` module doc).
///
/// Returns `Ok(())` when headroom is sufficient (or the query cannot be made —
/// fail-open for cross-platform safety). Returns a descriptive [`anyhow::Error`]
/// when free space is confirmed below the threshold so the error surfaces in the
/// run status / UI rather than silently filling the disk.
///
/// Call this at the start of [`ensure_uow_worktree`] and before cargo build steps
/// in the check runner. The check is cheap (one `statvfs` syscall) except on the
/// rare reclaim path, which does a bounded filesystem walk — acceptable since it
/// only runs when disk is already critically low.
pub fn ensure_disk_headroom(path: &Path, min_bytes: u64) -> anyhow::Result<()> {
    let mode = camerata_checks::janitor::janitor_mode();
    let mut reclaimed_log: Vec<camerata_checks::janitor::ReclaimLogEntry> = Vec::new();

    let outcome = camerata_checks::janitor::check_headroom_with_reclaim(
        min_bytes,
        || available_disk_bytes(path),
        || {
            if mode == camerata_checks::janitor::JanitorMode::Off {
                return 0;
            }
            let dry_run = mode == camerata_checks::janitor::JanitorMode::DryRun;
            camerata_checks::janitor::reclaim_zone_a_for_clone(
                path,
                true, // emergency: prune shared-target unconditionally, disk is critically low
                "headroom-guard",
                dry_run,
                |entry| reclaimed_log.push(entry.clone()),
            )
        },
    );

    match outcome {
        camerata_checks::janitor::HeadroomOutcome::CannotQuery => Ok(()), // fail-open, unchanged
        camerata_checks::janitor::HeadroomOutcome::Sufficient { .. } => Ok(()),
        camerata_checks::janitor::HeadroomOutcome::ReclaimedSufficient {
            reclaimed_bytes,
            available,
        } => {
            let reclaimed_gb = reclaimed_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let available_gb = available as f64 / (1024.0 * 1024.0 * 1024.0);
            tracing::info!(
                reclaimed_gb,
                available_gb,
                clone = %path.display(),
                "janitor: reclaimed Camerata scratch before worktree creation, headroom now sufficient"
            );
            Ok(())
        }
        camerata_checks::janitor::HeadroomOutcome::StillInsufficient {
            available,
            reclaimed_bytes,
        } => {
            let available_gb = available as f64 / (1024.0 * 1024.0 * 1024.0);
            let required_gb = min_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let reclaimed_gb = reclaimed_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let inventory = camerata_checks::janitor::scan_zone_b(path, &[]);
            let inventory_msg = camerata_checks::janitor::format_zone_b_inventory(&inventory, 5);
            let reclaimed_note = if reclaimed_bytes > 0 {
                format!(" (reclaimed {reclaimed_gb:.1} GB of Camerata scratch first)")
            } else {
                String::new()
            };
            let remedy = if inventory_msg.is_empty() {
                "reclaim space (remove stale worktrees under .camerata-worktrees/ or \
                 .camerata-shared-target/) before starting more work"
                    .to_string()
            } else {
                inventory_msg
            };
            anyhow::bail!(
                "insufficient disk headroom: {available_gb:.1} GB free, need >= {required_gb:.0} GB\
                 {reclaimed_note}; {remedy}"
            )
        }
    }
}

// ── Local git controls (issue #37) ───────────────────────────────────────────

/// How far HEAD is ahead of and behind its upstream tracking branch.
///
/// Both counts are `None` when the branch has no upstream tracking ref (e.g. a
/// freshly-created local branch that has never been pushed). Both are `Some(0)`
/// when the branch is exactly in sync with its upstream.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AheadBehind {
    /// Commits on HEAD not yet on the upstream.
    pub ahead: Option<u32>,
    /// Commits on the upstream not yet on HEAD.
    pub behind: Option<u32>,
}

/// Full inspection status for a repo's current HEAD — branch, dirty flag,
/// ahead/behind counts, and a human-readable one-liner. Returned by
/// [`git_status`] and surfaced in the cockpit's status bar for the repo.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RepoGitStatus {
    /// Current HEAD branch name (or `"HEAD"` when detached).
    pub branch: String,
    /// True when the working tree or index has uncommitted changes.
    pub dirty: bool,
    /// Counts relative to the upstream tracking branch.
    pub sync: AheadBehind,
    /// A concise human-readable summary of the above fields, suitable for a
    /// single status-bar line.
    pub detail: String,
}

/// Parse the raw output of `git rev-list --left-right --count HEAD...@{u}` into
/// an `AheadBehind`. The format is two tab-separated integers: `<ahead>\t<behind>`.
///
/// Returns `AheadBehind { ahead: None, behind: None }` for any malformed or
/// empty input (no upstream set, detached HEAD, new repo, etc.).
/// Exported for unit tests.
pub fn parse_ahead_behind(raw: &str) -> AheadBehind {
    let raw = raw.trim();
    if raw.is_empty() {
        return AheadBehind::default();
    }
    let parts: Vec<&str> = raw.split('\t').collect();
    if parts.len() != 2 {
        return AheadBehind::default();
    }
    match (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
        (Ok(a), Ok(b)) => AheadBehind {
            ahead: Some(a),
            behind: Some(b),
        },
        _ => AheadBehind::default(),
    }
}

/// Inspect the current HEAD of the working copy at `dir`: branch, dirty flag,
/// and how many commits ahead/behind the tracking branch. Pure-ish — no network.
///
/// The ahead/behind query (`git rev-list --left-right --count HEAD...@{u}`)
/// only reads what was fetched last time; call `pull_branch` / `clone_or_pull`
/// to refresh the remote view first.
pub async fn git_status(dir: &Path) -> anyhow::Result<RepoGitStatus> {
    // 1. Current branch name.
    let branch_out = git(Some(dir), &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let branch = if branch_out.status.success() {
        String::from_utf8_lossy(&branch_out.stdout)
            .trim()
            .to_string()
    } else {
        anyhow::bail!("git rev-parse: {}", stderr_of(&branch_out));
    };

    // 2. Dirty flag: any output from `git status --porcelain` means uncommitted changes.
    let dirty = git(Some(dir), &["status", "--porcelain"])
        .await
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);

    // 3. Ahead / behind the tracking branch (best-effort: no upstream → None counts).
    let sync = {
        let ab = git(
            Some(dir),
            &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
        )
        .await;
        match ab {
            Ok(o) if o.status.success() => parse_ahead_behind(&String::from_utf8_lossy(&o.stdout)),
            // No upstream set, detached HEAD, or empty repo — not an error.
            _ => AheadBehind::default(),
        }
    };

    // 4. Build the human-readable one-liner.
    let detail = build_status_detail(&branch, dirty, &sync);

    Ok(RepoGitStatus {
        branch,
        dirty,
        sync,
        detail,
    })
}

/// Build a concise status-bar string from the inspection result components.
/// Kept as a pure function so the UI can format the same data without calling git.
pub fn build_status_detail(branch: &str, dirty: bool, sync: &AheadBehind) -> String {
    let mut parts: Vec<String> = vec![format!("on {branch}")];
    // No upstream (either side `None`) — say nothing about sync.
    if let (Some(a), Some(b)) = (sync.ahead, sync.behind) {
        if a > 0 && b > 0 {
            parts.push(format!("{a} ahead, {b} behind"));
        } else if a > 0 {
            parts.push(format!("{a} ahead"));
        } else if b > 0 {
            parts.push(format!("{b} behind"));
        } else {
            parts.push("in sync".to_string());
        }
    }
    if dirty {
        parts.push("uncommitted changes".to_string());
    }
    parts.join(" · ")
}

/// A single commit in the log.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Commit {
    pub sha: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub date: String,
}

/// Branch list for a local checkout: the current HEAD branch plus all local branches.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BranchList {
    pub current: String,
    pub branches: Vec<String>,
}

/// Return the current branch and all local branch names in the working copy at `dir`.
pub async fn list_branches(dir: &Path) -> anyhow::Result<BranchList> {
    let current_out = git(Some(dir), &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let current = if current_out.status.success() {
        String::from_utf8_lossy(&current_out.stdout)
            .trim()
            .to_string()
    } else {
        anyhow::bail!("git rev-parse: {}", stderr_of(&current_out));
    };

    let branch_out = git(Some(dir), &["branch", "--format=%(refname:short)"]).await?;
    if !branch_out.status.success() {
        anyhow::bail!("git branch: {}", stderr_of(&branch_out));
    }
    let branches = String::from_utf8_lossy(&branch_out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    Ok(BranchList { current, branches })
}

/// Return the `limit` most-recent commits in the working copy at `dir`.
pub async fn git_log(dir: &Path, limit: usize) -> anyhow::Result<Vec<Commit>> {
    let limit_str = limit.to_string();
    let format_arg = "--pretty=format:%H\x1f%h\x1f%s\x1f%an\x1f%ad";
    let out = git(
        Some(dir),
        &["log", "-n", &limit_str, format_arg, "--date=short"],
    )
    .await?;

    // git won't error on an empty repo history — just yields no output.
    let text = String::from_utf8_lossy(&out.stdout);
    let mut commits = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.splitn(5, '\x1f').collect();
        if parts.len() == 5 {
            commits.push(Commit {
                sha: parts[0].to_string(),
                short: parts[1].to_string(),
                subject: parts[2].to_string(),
                author: parts[3].to_string(),
                date: parts[4].to_string(),
            });
        }
    }
    Ok(commits)
}

/// Parse `git log` `--pretty=format:%H\x1f%h\x1f%s\x1f%an\x1f%ad` raw output into commits.
/// Exported so unit tests can drive the parser without a real git process.
pub fn parse_git_log(raw: &str) -> Vec<Commit> {
    raw.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.splitn(5, '\x1f').collect();
            if parts.len() == 5 {
                Some(Commit {
                    sha: parts[0].to_string(),
                    short: parts[1].to_string(),
                    subject: parts[2].to_string(),
                    author: parts[3].to_string(),
                    date: parts[4].to_string(),
                })
            } else {
                None
            }
        })
        .collect()
}

/// Parse `git branch --format=%(refname:short)` raw output into branch names.
/// Exported so unit tests can drive the parser without a real git process.
pub fn parse_branch_list(current: &str, raw: &str) -> BranchList {
    let branches = raw
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    BranchList {
        current: current.trim().to_string(),
        branches,
    }
}

// ── Update-branch support (AI-assisted merge of a source branch into the UoW branch) ──

/// The set of branches a UoW can merge FROM, split by where they live. The
/// "Update branch" picker is populated from this: `local` are branches already in
/// the working copy, `origin` are remote-tracking branches (the `origin/` prefix
/// stripped). Both are empty for a repo that isn't cloned — a graceful, token-less
/// fallback so the UI can render an empty picker instead of erroring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct MergeSourceBranches {
    /// Local branch names (`git branch --format=%(refname:short)`).
    pub local: Vec<String>,
    /// Remote-tracking branch names under `origin/`, with the `origin/` prefix
    /// stripped (so a UI picker shows `main`, not `origin/main`). `origin/HEAD`
    /// is filtered out — it is a symbolic ref, not a mergeable branch.
    pub origin: Vec<String>,
}

/// Parse `git branch -r` raw output into the origin-tracking branch names, stripping
/// the `origin/` prefix and dropping the `origin/HEAD -> …` symbolic ref. Only
/// `origin/*` refs are kept (other remotes are ignored — Camerata's clones use a
/// single `origin`). Exported so tests can drive the parser without a real git process.
pub fn parse_origin_branches(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        // Drop the symbolic `origin/HEAD -> origin/main` line.
        .filter(|l| !l.contains("->"))
        .filter_map(|l| l.strip_prefix("origin/"))
        .map(|l| l.to_string())
        .collect()
}

/// List the branches a UoW can merge from in the working copy at `dir`: local
/// branches and `origin/*` remote-tracking branches (prefix stripped). Reads only
/// what is already in the clone (no network) — `clone_or_pull` refreshes the remote
/// view. Returns empty lists when `dir` is not a git checkout (graceful, token-less).
pub async fn list_merge_sources(dir: &Path) -> MergeSourceBranches {
    if !is_git_repo(dir) {
        return MergeSourceBranches::default();
    }
    let local = git(Some(dir), &["branch", "--format=%(refname:short)"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let origin = git(Some(dir), &["branch", "-r"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_origin_branches(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    MergeSourceBranches { local, origin }
}

/// The outcome of attempting a `git merge <source>` into the current branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// The merge completed cleanly (fast-forward or an auto-created merge commit). No
    /// agent is needed. Carries git's stdout summary.
    Clean(String),
    /// The merge left conflicts in the working tree. The repo is mid-merge; a gated
    /// agent must resolve the markers and the server then completes the commit. Carries
    /// the list of conflicted paths (from `git diff --name-only --diff-filter=U`).
    Conflicts(Vec<String>),
}

/// Whether the working tree at `dir` is mid-merge (a `MERGE_HEAD` exists). Used to
/// decide between completing the merge commit and reporting a clean fast-forward.
pub async fn is_merge_in_progress(dir: &Path) -> bool {
    git(
        Some(dir),
        &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"],
    )
    .await
    .map(|o| o.status.success())
    .unwrap_or(false)
}

/// The paths with unresolved merge conflicts in the working tree at `dir`.
pub async fn conflicted_paths(dir: &Path) -> Vec<String> {
    git(Some(dir), &["diff", "--name-only", "--diff-filter=U"])
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Run `git merge <source>` in the working copy at `dir` (already on the target branch).
///
/// `--no-edit` is passed so a clean merge auto-commits with the default message instead
/// of opening an editor (which would hang headless). A clean result returns
/// [`MergeOutcome::Clean`]; a conflict returns [`MergeOutcome::Conflicts`] with the
/// conflicted paths (the repo is left mid-merge for the agent to resolve). A merge that
/// fails for a NON-conflict reason (e.g. unknown ref) is an `Err`, NOT a false conflict.
pub async fn merge_source(dir: &Path, source: &str) -> anyhow::Result<MergeOutcome> {
    let out = git(Some(dir), &["merge", "--no-edit", source]).await?;
    if out.status.success() {
        return Ok(MergeOutcome::Clean(
            String::from_utf8_lossy(&out.stdout).trim().to_string(),
        ));
    }
    // A merge can fail for two distinct reasons: real conflicts (recoverable — the agent
    // resolves them) or a hard error (unknown ref, not a repo, dirty tree). Distinguish
    // them by whether the tree is now mid-merge with conflicted paths.
    let conflicts = conflicted_paths(dir).await;
    if !conflicts.is_empty() {
        return Ok(MergeOutcome::Conflicts(conflicts));
    }
    // No conflicted paths but the merge failed → a hard error. Surface git's stderr.
    anyhow::bail!("git merge {source}: {}", stderr_of(&out));
}

/// Abort an in-progress merge, restoring the working tree to the pre-merge state.
/// Best-effort: used on the fail-closed path so a merge that can't be completed never
/// leaves a half-merged tree behind.
pub async fn merge_abort(dir: &Path) -> anyhow::Result<()> {
    let out = git(Some(dir), &["merge", "--abort"]).await?;
    if out.status.success() {
        return Ok(());
    }
    anyhow::bail!("git merge --abort: {}", stderr_of(&out));
}

/// Complete an in-progress merge by committing the (now resolved + staged) tree.
/// `--no-edit` keeps git's default merge message. Returns the commit stdout. Errors if
/// there are still unresolved conflicts (git refuses to commit), which the caller treats
/// as a failed resolution.
pub async fn commit_merge(dir: &Path) -> anyhow::Result<String> {
    let out = git(Some(dir), &["commit", "--no-edit"]).await?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    anyhow::bail!("git commit (merge): {}", stderr_of(&out));
}

/// Complete an in-progress merge with an explicit `message` (instead of git's auto-generated
/// `Merge branch ...` subject). `git commit -m <message>` in the merging state records the
/// merge commit with the given message, letting Camerata author a process-rule-compliant merge
/// message rather than bypassing the gate.
pub async fn commit_merge_with_message(dir: &Path, message: &str) -> anyhow::Result<String> {
    let out = git(Some(dir), &["commit", "-m", message]).await?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    anyhow::bail!("git commit (merge): {}", stderr_of(&out));
}

/// Fetch a single `branch` from origin into the local `origin/<branch>` tracking ref,
/// using an authenticated transient URL (token never lands in `.git/config`). Used by
/// the update-branch flow when the merge source is an origin branch, so the local
/// `origin/<branch>` ref is current before the merge. No fast-forward of any local branch.
pub async fn fetch_branch(dir: &Path, repo: &str, branch: &str, token: &str) -> anyhow::Result<()> {
    require_github_repo(repo)?;
    let out = git_network_step(dir, &["fetch"], &authed_url(repo, token), &[branch]).await?;
    if out.status.success() {
        return Ok(());
    }
    anyhow::bail!("git fetch {branch}: {}", stderr_of(&out));
}

/// Fetch EVERY branch from origin into its local `refs/remotes/origin/*` tracking ref, using an
/// authenticated transient URL (the token never lands in `.git/config`). Unlike [`fetch_branch`]
/// (a single named branch), this brings the full set of origin branches up to date locally in one
/// call, e.g. so the branch list / ahead-behind counts reflect branches other people pushed. Never
/// touches the working tree or any local branch — a pure network refresh.
pub async fn fetch_all(dir: &Path, repo: &str, token: &str) -> anyhow::Result<String> {
    require_github_repo(repo)?;
    let out = git_network_step(
        dir,
        &["fetch"],
        &authed_url(repo, token),
        &["+refs/heads/*:refs/remotes/origin/*"],
    )
    .await?;
    if out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !stdout.is_empty() {
            return Ok(stdout);
        }
        return Ok(stderr_of(&out));
    }
    anyhow::bail!("git fetch --all: {}", stderr_of(&out));
}

/// What [`commit_all`] answers when the working tree held nothing to commit.
pub(crate) const NOTHING_TO_COMMIT: &str = "nothing to commit: working tree clean";

/// Stage all changes with `git add -A` then commit with `message`. Returns the
/// commit output, or [`NOTHING_TO_COMMIT`] if the tree was already clean: a caller that needs
/// work to have been done must check for it, this is not a failure here.
pub async fn commit_all(dir: &Path, message: &str) -> anyhow::Result<String> {
    let add = git(Some(dir), &["add", "-A"]).await?;
    if !add.status.success() {
        anyhow::bail!("git add: {}", stderr_of(&add));
    }
    let commit = git(Some(dir), &["commit", "-m", message]).await?;
    if commit.status.success() {
        let out = String::from_utf8_lossy(&commit.stdout).trim().to_string();
        return Ok(out);
    }
    let err = stderr_of(&commit);
    let stdout = String::from_utf8_lossy(&commit.stdout);
    if err.contains("nothing to commit") || stdout.contains("nothing to commit") {
        return Ok(NOTHING_TO_COMMIT.to_string());
    }
    anyhow::bail!("git commit: {err}");
}

/// Turn a bare directory (freshly scaffolded, no git history at all) into a git repo
/// with one initial commit on `main`. Used only by the create-app flow (Part 2 of the
/// scaffolder, `crate::create_app`) — every other function in this module operates on
/// an already-cloned repo.
///
/// Sets a LOCAL (repo-scoped, not global) commit identity before committing: a
/// freshly scaffolded app has no prior git identity to inherit, and the environment
/// running Camerata may have no global `user.name`/`user.email` configured at all (a
/// bare CI container, a fresh machine) — without this, the initial commit would fail
/// with git's "Please tell me who you are" error.
pub async fn init_repo_with_initial_commit(dir: &Path, message: &str) -> anyhow::Result<()> {
    let init = git(Some(dir), &["init", "-b", "main"]).await?;
    if !init.status.success() {
        anyhow::bail!("git init: {}", stderr_of(&init));
    }
    let email = git(
        Some(dir),
        &["config", "user.email", "camerata-scaffold@camerata.local"],
    )
    .await?;
    if !email.status.success() {
        anyhow::bail!("git config user.email: {}", stderr_of(&email));
    }
    let name = git(Some(dir), &["config", "user.name", "Camerata Scaffolder"]).await?;
    if !name.status.success() {
        anyhow::bail!("git config user.name: {}", stderr_of(&name));
    }
    commit_all(dir, message).await?;
    Ok(())
}

/// Point `dir`'s `origin` remote at `repo`'s TOKENLESS URL. Used right after
/// [`init_repo_with_initial_commit`], before the actual (authenticated, transient)
/// push — mirrors every other path in this module: the token only ever appears in a
/// throwaway push argument (see [`push_branch`]), never in a persisted remote.
pub async fn set_origin(dir: &Path, repo: &str) -> anyhow::Result<()> {
    let out = git(Some(dir), &["remote", "add", "origin", &clean_url(repo)]).await?;
    if out.status.success() {
        return Ok(());
    }
    anyhow::bail!("git remote add origin: {}", stderr_of(&out));
}

/// Snapshot any uncommitted changes in `dir` with a `camerata: snapshot <task>` commit.
///
/// Idempotent: when the working tree is already clean (nothing to commit), this is a no-op
/// and returns `Ok(None)`. When there are staged or unstaged changes, they are committed and
/// the new commit SHA is returned as `Ok(Some(sha))`.
///
/// This is called at each natural per-task boundary (dev-run iteration completing, delegate
/// child completing, fan-out worker completing) so that uncommitted work is never left
/// unprotected between tasks — a later `git worktree remove` or branch clobber cannot lose it.
pub async fn snapshot_worktree(dir: &Path, task: &str) -> anyhow::Result<Option<String>> {
    let msg = format!("camerata: snapshot {task}");
    match commit_all(dir, &msg).await {
        Ok(out) if out == NOTHING_TO_COMMIT => Ok(None),
        Ok(out) => {
            // Extract the short SHA from the commit output (git prints e.g. "[branch abc1234] ...")
            let sha = out
                .split_whitespace()
                .find(|t| t.len() >= 6 && t.chars().all(|c| c.is_ascii_hexdigit()))
                .map(|t| t.to_string());
            Ok(sha)
        }
        Err(e) => Err(e),
    }
}

/// Push `branch` to origin using an authenticated transient URL (token never lands
/// in `.git/config`), without the repository's own programs (`tests/network_steps.rs`).
///
/// Who calls it:
/// - Operator actions: the Git settings push (`routes/settings_git.rs`), opening a PR for a
///   unit (`routes/uow_state.rs`), opening a PR from an investigation
///   (`routes/investigation_pr.rs`) and creating a new app (`create_app.rs`).
/// - The governed runs, on their own after the server's local commit: the dev implement run
///   (`dev_implement_run.rs`) and the PR-resolve run (`pr_resolve_run.rs`). They push only
///   where `governed_push::governed_run_push` allows it: never on a client engagement or when
///   the project cannot be read, whatever tokens are set (the push waits for the operator), and
///   on a non-client project only when a GitHub token is set.
///
/// Two more pushes do not go through this function, and both are operator actions: `ship`
/// (the Git settings ship step, `routes/settings_git.rs`: push, then open a PR) and the
/// onboarding governance branch force push in `apply_local` (`apply_local_and_push`,
/// `routes/onboarding.rs`), which touches only `camerata/onboard-governance`.
///
/// This function refuses a repository itself, first thing (`client_delivery::refuse_client_repo`,
/// #785): it pushes only to a repository an internal project lists and no client engagement lists.
/// The routes that call it also sit behind `client_delivery::delivery_gate`, which shows the notice
/// early. The guarded push to a client repository (only the exact commit the operator approved)
/// is #408, not built yet.
pub async fn push_branch(
    projects: &crate::project::ProjectStore,
    dir: &Path,
    repo: &str,
    branch: &str,
    token: &str,
) -> anyhow::Result<()> {
    crate::client_delivery::refuse_client_repo(projects, repo)?;
    #[cfg(test)]
    if let Some(e) = outbound::intercept("push_branch", repo) {
        return Err(e);
    }
    require_github_repo(repo)?;
    camerata_api_types::uow::validate_repo_name(repo).map_err(|e| anyhow::anyhow!(e))?;
    let out = git_network_step(dir, &["push"], &authed_url(repo, token), &[branch]).await?;
    if out.status.success() {
        return Ok(());
    }
    anyhow::bail!("git push {branch}: {}", stderr_of(&out));
}

/// Fast-forward `branch` from origin using an authenticated transient URL.
pub async fn pull_branch(
    dir: &Path,
    repo: &str,
    branch: &str,
    token: &str,
) -> anyhow::Result<String> {
    require_github_repo(repo)?;
    camerata_api_types::uow::validate_repo_name(repo).map_err(|e| anyhow::anyhow!(e))?;
    let out = git_network_step(
        dir,
        &["pull", "--ff-only"],
        &authed_url(repo, token),
        &[branch],
    )
    .await?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    anyhow::bail!("git pull {branch}: {}", stderr_of(&out));
}

/// Switch to an existing local branch (no creation). Use `create_branch_at` to create + switch.
pub async fn switch_branch(dir: &Path, branch: &str) -> anyhow::Result<()> {
    let out = git(Some(dir), &["checkout", branch]).await?;
    if out.status.success() {
        return Ok(());
    }
    anyhow::bail!("git checkout {branch}: {}", stderr_of(&out));
}

/// Create a new branch at `dir` and switch to it. If the branch already exists, just
/// switch to it. This variant takes the resolved `dir` directly (unlike `create_branch`
/// which accepts root + repo identifiers).
pub async fn create_branch_at(dir: &Path, branch: &str) -> anyhow::Result<()> {
    let created = git(Some(dir), &["checkout", "-b", branch]).await?;
    if created.status.success() {
        return Ok(());
    }
    // Branch already exists — switch to it.
    let switched = git(Some(dir), &["checkout", branch]).await?;
    if switched.status.success() {
        return Ok(());
    }
    anyhow::bail!("git checkout {branch}: {}", stderr_of(&switched))
}

/// Cherry-pick `sha` onto the current HEAD branch. On conflict, returns the stderr so
/// the UI can show it; the repo is left in conflict state (the user resolves or aborts).
pub async fn cherry_pick(dir: &Path, sha: &str) -> anyhow::Result<String> {
    let out = git(Some(dir), &["cherry-pick", sha]).await?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    // Don't silently swallow the conflict — return it so the UI shows it.
    let detail = stderr_of(&out);
    anyhow::bail!("cherry-pick {sha}: {detail}");
}

/// Open a governance PR from an already-pushed branch (the explicit, separate step after
/// `apply_local_and_push`). Returns the PR URL; tolerant of a pre-existing open PR.
pub async fn open_branch_pr(
    projects: &crate::project::ProjectStore,
    repo: &str,
    branch: &str,
    title: &str,
    body: &str,
    token: &str,
) -> anyhow::Result<String> {
    open_pr(projects, repo, branch, title, body, token).await
}

/// Push the local branch to GitHub (authenticated transient command), then open a PR
/// into the default branch. Returns the PR URL. This is the explicit ship step.
pub async fn ship(
    projects: &crate::project::ProjectStore,
    repo: &str,
    branch: &str,
    title: &str,
    body: &str,
    root: &Path,
    token: &str,
) -> anyhow::Result<String> {
    crate::client_delivery::refuse_client_repo(projects, repo)?;
    #[cfg(test)]
    if let Some(e) = outbound::intercept("ship", repo) {
        return Err(e);
    }
    require_github_repo(repo)?;
    let dir = repo_dir(root, repo);
    if !is_git_repo(&dir) {
        anyhow::bail!("{repo} is not cloned yet");
    }
    // 1. Push the branch using the authenticated URL (token stays out of config).
    let push = git_network_step(&dir, &["push"], &authed_url(repo, token), &[branch]).await?;
    if !push.status.success() {
        anyhow::bail!("git push {branch}: {}", stderr_of(&push));
    }
    // 2. Open the PR via the GitHub API.
    open_pr(projects, repo, branch, title, body, token).await
}

/// Open a PR for `head` into the repo's default branch (tolerant of a pre-existing
/// open PR, which it returns). Mirrors the transport pattern used by `arm`.
async fn open_pr(
    projects: &crate::project::ProjectStore,
    repo: &str,
    head: &str,
    title: &str,
    body: &str,
    token: &str,
) -> anyhow::Result<String> {
    open_pr_with_base(projects, repo, head, None, title, body, token)
        .await
        .map(|p| p.url)
}

/// The result of opening (or discovering) a PR: its number AND its html_url. The PR
/// lifecycle stores the number on the UoW so it can be re-resolved later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedPr {
    /// The PR number (`#N`).
    pub number: u64,
    /// The PR's html_url.
    pub url: String,
}

/// Open a PR for `head` into a CHOSEN `base` branch (the console's target/base picker),
/// returning the PR number + url. `None` for `base` falls back to the repo's default
/// branch. Tolerant of a pre-existing PR for the head (state=all so a merged/closed one
/// is also discovered + returned). This is the number-carrying variant used by the PR
/// lifecycle; the plain [`open_pr`] keeps returning just the url for `ship`/governance.
pub async fn open_pr_with_base(
    projects: &crate::project::ProjectStore,
    repo: &str,
    head: &str,
    base: Option<&str>,
    title: &str,
    body: &str,
    token: &str,
) -> anyhow::Result<OpenedPr> {
    use camerata_worktracker::{HttpTransport, ReqwestTransport};

    crate::client_delivery::refuse_client_repo(projects, repo)?;
    #[cfg(test)]
    if let Some(e) = outbound::intercept("open_pr_with_base", repo) {
        return Err(e);
    }

    camerata_api_types::uow::validate_repo_name(repo).map_err(|e| anyhow::anyhow!(e))?;
    require_github_repo(repo)?;
    let (owner, _name) = repo
        .split_once('/')
        .ok_or_else(|| anyhow::anyhow!("repo must be owner/repo, got {repo}"))?;
    let transport = ReqwestTransport::new(format!("Bearer {token}"))?;
    let api = "https://api.github.com";

    let base = match base.filter(|b| !b.trim().is_empty()) {
        Some(b) => b.to_string(),
        None => {
            let meta = transport.get(&format!("{api}/repos/{repo}")).await?;
            if !(200..300).contains(&meta.status) {
                anyhow::bail!("GET repo {repo}: HTTP {} {}", meta.status, meta.body);
            }
            serde_json::from_str::<serde_json::Value>(&meta.body)?["default_branch"]
                .as_str()
                .unwrap_or("main")
                .to_string()
        }
    };

    let pr_body = serde_json::json!({
        "title": title,
        "head": head,
        "base": base,
        "body": body,
    });
    let pr = transport
        .post(&format!("{api}/repos/{repo}/pulls"), &pr_body.to_string())
        .await?;
    if (200..300).contains(&pr.status) {
        let v: serde_json::Value = serde_json::from_str(&pr.body)?;
        return Ok(OpenedPr {
            number: v["number"].as_u64().unwrap_or_default(),
            url: v["html_url"].as_str().unwrap_or_default().to_string(),
        });
    }
    // A PR for this head may already exist — find and return it (state=all so a
    // merged/closed PR is also surfaced, not just an open one).
    if pr.status == 422 {
        let list = transport
            .get(&format!(
                "{api}/repos/{repo}/pulls?head={owner}:{head}&state=all"
            ))
            .await?;
        if let Ok(serde_json::Value::Array(arr)) = serde_json::from_str(&list.body) {
            if let Some(first) = arr.first() {
                return Ok(OpenedPr {
                    number: first["number"].as_u64().unwrap_or_default(),
                    url: first["html_url"].as_str().unwrap_or_default().to_string(),
                });
            }
        }
    }
    anyhow::bail!("open PR: HTTP {} {}", pr.status, pr.body)
}

/// A recording stand-in for the code host, for the delivery-guard tests (#785). Every delivery
/// primitive in this file (and `arm::arm_repo`) reports itself here before it touches git or the
/// network. A repository whose owner starts with `recorded-` is a test repository: the primitive
/// then stops at the report and returns an error, so a test can show that a route did NOT reach
/// the code host (no call recorded) and that an internal project DID (one call recorded) without
/// any network. Any other repository is recorded and left alone.
#[cfg(test)]
pub(crate) mod outbound {
    use std::sync::Mutex;

    static CALLS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

    /// The owner prefix that marks a repository as a recorded test repository.
    pub(crate) const OWNER_PREFIX: &str = "recorded-";

    /// Record a call of delivery primitive `kind` for `repo`. `Some(error)` for a recorded test
    /// repository: the caller returns it instead of going on.
    pub(crate) fn intercept(kind: &str, repo: &str) -> Option<anyhow::Error> {
        CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((kind.to_string(), repo.to_string()));
        repo.starts_with(OWNER_PREFIX)
            .then(|| anyhow::anyhow!("recorded by the test code host: {kind} {repo}"))
    }

    /// The primitives called for `repo` so far, in order.
    pub(crate) fn calls_for(repo: &str) -> Vec<String> {
        CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, r)| r == repo)
            .map(|(k, _)| k.clone())
            .collect()
    }
}

#[cfg(test)]
#[path = "workspace_token_tests.rs"]
mod token_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_that_is_not_owner_slash_repo_resolves_to_no_directory() {
        let root = "/work/root";
        assert_eq!(
            resolve_repo_dir(None, Some(root), "acme/api"),
            Some(PathBuf::from("/work/root/acme/api"))
        );
        for bad in ["../../other", "..", "a/b/c", "acme/a pi", "/etc", "x"] {
            assert_eq!(
                resolve_repo_dir(None, Some(root), bad),
                None,
                "{bad:?} must not become a path under the workspace root"
            );
            assert_eq!(
                resolve_repo_dir(Some("/configured/path"), Some(root), bad),
                None,
                "{bad:?} is refused even when a path override exists"
            );
        }
    }

    #[tokio::test]
    async fn push_and_pull_refuse_a_repository_that_is_not_owner_slash_repo() {
        let dir = std::env::temp_dir();
        for bad in ["../../other", "a/b/c", "acme/a pi"] {
            // The delivery guard reads a name that is not `owner/repo` as unknown and refuses it
            // before anything else (#785); pull has no guard and says what is wrong.
            let err = push_branch(
                &crate::project::ProjectStore::with_internal_repos_for_test(&["acme/api"]),
                &dir,
                bad,
                "main",
                "tok",
            )
            .await
            .unwrap_err();
            assert!(crate::client_delivery::refusal_in(&err).is_some(), "{err}");
            let err = pull_branch(&dir, bad, "main", "tok").await.unwrap_err();
            assert!(err.to_string().contains("not a valid repository"), "{err}");
        }
    }

    #[test]
    fn repo_dir_nests_owner_and_repo_under_root() {
        let root = Path::new("/Users/auditor/Camerata");
        let dir = repo_dir(root, "acme/api");
        assert!(dir.ends_with("acme/api"));
        assert!(dir.starts_with("/Users/auditor/Camerata"));
    }

    #[test]
    fn only_a_plain_owner_repo_spec_names_a_checkout_folder() {
        for ok in ["acme/api", "Acme-Corp/api.v2", "a_b/c-d"] {
            assert!(is_owner_repo_spec(ok), "{ok}");
        }
        for refused in [
            "acme",
            "acme/",
            "/api",
            "acme/api/extra",
            "../api",
            "acme/..",
            "acme/.",
            "./api",
            "acme\\api",
            "acme/api\u{0}",
            "",
            " acme/api",
        ] {
            assert!(!is_owner_repo_spec(refused), "{refused:?}");
        }
    }

    /// Each repo, and so each client, gets its own folder: two distinct specs never resolve to
    /// the same folder or to one inside the other, and a spec that could (a bare owner, a
    /// traversal) resolves to no folder at all.
    #[test]
    fn distinct_repos_never_share_or_nest_a_checkout_folder() {
        let root = "/work";
        let a = resolve_repo_dir(None, Some(root), "client-a/api").unwrap();
        let b = resolve_repo_dir(None, Some(root), "client-b/api").unwrap();
        let c = resolve_repo_dir(None, Some(root), "client-a/web").unwrap();
        for (x, y) in [(&a, &b), (&a, &c), (&b, &c)] {
            assert_ne!(x, y);
            assert!(!x.starts_with(y) && !y.starts_with(x), "{x:?} vs {y:?}");
        }
        assert_eq!(resolve_repo_dir(None, Some(root), "client-a"), None);
        assert_eq!(resolve_repo_dir(None, Some(root), "client-a/api/x"), None);
        assert_eq!(resolve_repo_dir(None, Some(root), "../../etc"), None);
    }

    #[tokio::test]
    async fn clone_or_pull_refuses_a_spec_that_is_not_owner_repo() {
        let root = tempfile::tempdir().unwrap();
        let out = clone_or_pull(root.path(), "../escape", "unused-token").await;
        assert!(!out.cloned);
        assert!(out.detail.contains("owner/repo"), "{}", out.detail);
        assert!(
            std::fs::read_dir(root.path()).unwrap().next().is_none(),
            "nothing was created"
        );
    }

    #[test]
    fn parses_owner_repo_from_remote_urls() {
        assert_eq!(
            parse_owner_repo("https://github.com/acme/api.git"),
            Some("acme/api".into())
        );
        assert_eq!(
            parse_owner_repo("https://github.com/acme/api"),
            Some("acme/api".into())
        );
        assert_eq!(
            parse_owner_repo("git@github.com:acme/api.git"),
            Some("acme/api".into())
        );
        assert_eq!(
            parse_owner_repo("git@github.com:acme/api.git\n"),
            Some("acme/api".into())
        );
        // Non-GitHub or malformed -> None.
        assert_eq!(parse_owner_repo("https://gitlab.com/acme/api.git"), None);
        assert_eq!(parse_owner_repo("not a url"), None);
    }

    /// The remote-match guard is what stands between "delete this folder" and the wrong
    /// folder, so the host must be EXACTLY github.com: a lookalike host that merely contains
    /// the string must never parse as a GitHub identity.
    #[test]
    fn parse_owner_repo_requires_the_exact_github_host() {
        for lookalike in [
            "https://notgithub.com/acme/api.git",
            "https://github.com.evil.example/acme/api.git",
            "https://evil.example/github.com/acme/api.git",
            "git@notgithub.com:acme/api.git",
            "https://gitlab.com/acme/github.com",
            "https://user:github.com@evil.example/acme/api.git",
        ] {
            assert_eq!(parse_owner_repo(lookalike), None, "{lookalike}");
        }
        // The forms that must keep working.
        for (url, want) in [
            ("https://github.com/acme/api/", "acme/api"),
            ("https://GitHub.com/Acme/Api.git", "Acme/Api"),
            (
                "https://x-access-token:tok@github.com/acme/api.git",
                "acme/api",
            ),
            ("https://github.com:443/acme/api.git", "acme/api"),
            ("ssh://git@github.com/acme/api.git", "acme/api"),
            ("git@github.com:acme/api", "acme/api"),
            ("github.com/acme/api", "acme/api"),
        ] {
            assert_eq!(parse_owner_repo(url).as_deref(), Some(want), "{url}");
        }
    }

    #[test]
    fn scrub_remote_url_drops_credentials_and_keeps_everything_else() {
        assert_eq!(
            scrub_remote_url("https://x-access-token:ghp_abc@github.com/acme/api.git"),
            "https://github.com/acme/api.git"
        );
        assert_eq!(
            scrub_remote_url("https://ghp_onlyatoken@github.com/acme/api.git"),
            "https://github.com/acme/api.git"
        );
        assert_eq!(
            scrub_remote_url("http://u:p@host.example:8080/a/b.git"),
            "http://host.example:8080/a/b.git"
        );
        // Not credentials: an ssh user, an scp-style remote, a clean https URL.
        assert_eq!(
            scrub_remote_url("ssh://git@github.com/acme/api.git"),
            "ssh://git@github.com/acme/api.git"
        );
        assert_eq!(
            scrub_remote_url("git@github.com:acme/api.git"),
            "git@github.com:acme/api.git"
        );
        assert_eq!(
            scrub_remote_url("https://github.com/acme/api.git"),
            "https://github.com/acme/api.git"
        );
        assert_eq!(
            scrub_remote_url("  https://github.com/a/b \n"),
            "https://github.com/a/b"
        );
    }

    #[test]
    fn url_helpers_inject_and_scrub_token() {
        assert_eq!(clean_url("acme/api"), "https://github.com/acme/api.git");
        let a = authed_url("acme/api", "ghp_secret");
        assert!(a.contains("x-access-token:ghp_secret@github.com/acme/api.git"));
        // The clean URL never carries the token.
        assert!(!clean_url("acme/api").contains("ghp_secret"));
    }

    #[tokio::test]
    async fn status_reports_not_cloned_for_empty_root() {
        let root = std::env::temp_dir().join(format!("camerata-ws-empty-{}", std::process::id()));
        let st = checkout_status(&root, "acme/api").await;
        assert!(!st.cloned);
        assert_eq!(st.detail, "not cloned yet");
    }

    // Full git round-trip against a local "remote" — exercises clone, branch, status,
    // and the token-scrubbed origin, with no network.
    // ── Tests for the new git-controls parsers (issue #37) ──────────────────

    #[test]
    fn parse_git_log_parses_valid_lines() {
        let raw = "abc123\x1fabc\x1ffix: the bug\x1fAlice\x1f2024-01-15\n\
                   def456\x1fdef\x1ffeat: new thing\x1fBob\x1f2024-01-14";
        let commits = parse_git_log(raw);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].sha, "abc123");
        assert_eq!(commits[0].short, "abc");
        assert_eq!(commits[0].subject, "fix: the bug");
        assert_eq!(commits[0].author, "Alice");
        assert_eq!(commits[0].date, "2024-01-15");
        assert_eq!(commits[1].sha, "def456");
        assert_eq!(commits[1].subject, "feat: new thing");
    }

    #[test]
    fn parse_git_log_tolerates_empty_input() {
        let commits = parse_git_log("");
        assert!(commits.is_empty());
    }

    #[test]
    fn parse_git_log_skips_malformed_lines() {
        // A line with only 3 fields should be skipped; the valid one after it parses.
        let raw = "bad\x1fline\x1fonly-three\n\
                   abc\x1fABC\x1fgood: commit\x1fAuthor\x1f2024-02-01";
        let commits = parse_git_log(raw);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].short, "ABC");
    }

    #[test]
    fn parse_git_log_subject_may_contain_record_separator_via_splitn5() {
        // splitn(5, ..) ensures only the first 4 fields split; the subject can contain spaces.
        let raw = "sha1\x1fsh1\x1fsubject with spaces here\x1fAuthor Name\x1f2024-03-10";
        let commits = parse_git_log(raw);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].subject, "subject with spaces here");
        assert_eq!(commits[0].author, "Author Name");
    }

    #[test]
    fn parse_branch_list_builds_branch_list() {
        let raw = "main\nfeature/foo\ncamerata/work\n";
        let bl = parse_branch_list("feature/foo", raw);
        assert_eq!(bl.current, "feature/foo");
        assert_eq!(bl.branches, vec!["main", "feature/foo", "camerata/work"]);
    }

    #[test]
    fn parse_branch_list_trims_whitespace() {
        let raw = "  main  \n  other  ";
        let bl = parse_branch_list("  main  ", raw);
        assert_eq!(bl.current, "main");
        assert!(bl.branches.iter().all(|b| b == b.trim()));
    }

    #[tokio::test]
    async fn clone_branch_and_status_round_trip() {
        let base = std::env::temp_dir().join(format!("camerata-ws-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let origin = base.join("origin");
        let workspace = base.join("workspace");
        std::fs::create_dir_all(&origin).unwrap();

        // Build a tiny upstream repo with one commit on `main`.
        let g = |dir: &Path, args: &[&str]| {
            std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(dir)
                .args(args)
                .output()
                .expect("git runs")
        };
        g(&origin, &["init", "-q", "-b", "main"]);
        g(&origin, &["config", "user.email", "t@example.com"]);
        g(&origin, &["config", "user.name", "Test"]);
        std::fs::write(origin.join("README.md"), "hi").unwrap();
        g(&origin, &["add", "."]);
        g(&origin, &["commit", "-q", "-m", "init"]);

        // Clone it into the workspace via a file:// "authed" URL stand-in.
        let dir = repo_dir(&workspace, "local/demo");
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        let out = git(
            None,
            &["clone", &origin.to_string_lossy(), &dir.to_string_lossy()],
        )
        .await
        .unwrap();
        assert!(out.status.success(), "clone: {}", stderr_of(&out));

        // Status: cloned, on a branch, clean.
        let st = checkout_status(&workspace, "local/demo").await;
        assert!(st.cloned);
        assert!(st.branch.is_some());
        assert!(!st.dirty);

        // Create a working branch and prove status reflects it.
        create_branch(&workspace, "local/demo", "camerata/work")
            .await
            .unwrap();
        let st2 = checkout_status(&workspace, "local/demo").await;
        assert_eq!(st2.branch.as_deref(), Some("camerata/work"));

        // A local edit makes it dirty.
        std::fs::write(dir.join("new.txt"), "x").unwrap();
        let st3 = checkout_status(&workspace, "local/demo").await;
        assert!(st3.dirty);

        let _ = std::fs::remove_dir_all(&base);
    }

    // ── Tests for parse_ahead_behind + build_status_detail (issue #37 addendum) ─

    #[test]
    fn parse_ahead_behind_clean_sync() {
        // Both zero means in sync.
        let ab = parse_ahead_behind("0\t0");
        assert_eq!(ab.ahead, Some(0));
        assert_eq!(ab.behind, Some(0));
    }

    #[test]
    fn parse_ahead_behind_ahead_only() {
        let ab = parse_ahead_behind("3\t0");
        assert_eq!(ab.ahead, Some(3));
        assert_eq!(ab.behind, Some(0));
    }

    #[test]
    fn parse_ahead_behind_behind_only() {
        let ab = parse_ahead_behind("0\t5");
        assert_eq!(ab.ahead, Some(0));
        assert_eq!(ab.behind, Some(5));
    }

    #[test]
    fn parse_ahead_behind_both_diverged() {
        let ab = parse_ahead_behind("2\t4");
        assert_eq!(ab.ahead, Some(2));
        assert_eq!(ab.behind, Some(4));
    }

    #[test]
    fn parse_ahead_behind_empty_input_gives_none() {
        // No upstream tracking branch: git exits non-zero, we get empty string.
        let ab = parse_ahead_behind("");
        assert_eq!(ab.ahead, None);
        assert_eq!(ab.behind, None);
    }

    #[test]
    fn parse_ahead_behind_malformed_gives_none() {
        // Only one field (git ate the tab somehow) — no panic, just None.
        let ab = parse_ahead_behind("3");
        assert_eq!(ab.ahead, None);
        assert_eq!(ab.behind, None);
    }

    #[test]
    fn parse_ahead_behind_non_numeric_gives_none() {
        let ab = parse_ahead_behind("a\tb");
        assert_eq!(ab.ahead, None);
        assert_eq!(ab.behind, None);
    }

    #[test]
    fn parse_ahead_behind_strips_trailing_newline() {
        // git appends a newline; we should still parse correctly.
        let ab = parse_ahead_behind("1\t2\n");
        assert_eq!(ab.ahead, Some(1));
        assert_eq!(ab.behind, Some(2));
    }

    #[test]
    fn build_status_detail_in_sync_clean() {
        let sync = AheadBehind {
            ahead: Some(0),
            behind: Some(0),
        };
        let s = build_status_detail("main", false, &sync);
        assert_eq!(s, "on main · in sync");
    }

    #[test]
    fn build_status_detail_dirty_ahead() {
        let sync = AheadBehind {
            ahead: Some(2),
            behind: Some(0),
        };
        let s = build_status_detail("feature/x", true, &sync);
        assert_eq!(s, "on feature/x · 2 ahead · uncommitted changes");
    }

    #[test]
    fn build_status_detail_behind_only() {
        let sync = AheadBehind {
            ahead: Some(0),
            behind: Some(3),
        };
        let s = build_status_detail("main", false, &sync);
        assert_eq!(s, "on main · 3 behind");
    }

    #[test]
    fn build_status_detail_diverged() {
        let sync = AheadBehind {
            ahead: Some(1),
            behind: Some(2),
        };
        let s = build_status_detail("fix/bug", false, &sync);
        assert_eq!(s, "on fix/bug · 1 ahead, 2 behind");
    }

    #[test]
    fn build_status_detail_no_upstream() {
        // No upstream: ahead/behind are None — only branch + dirty mentioned.
        let sync = AheadBehind::default();
        let s = build_status_detail("local-branch", true, &sync);
        assert_eq!(s, "on local-branch · uncommitted changes");
    }

    #[test]
    fn build_status_detail_no_upstream_clean() {
        let sync = AheadBehind::default();
        let s = build_status_detail("local-branch", false, &sync);
        assert_eq!(s, "on local-branch");
    }

    // ── Update-branch: origin-branch parsing (no real git) ──────────────────

    #[test]
    fn parse_origin_branches_strips_prefix_and_drops_head() {
        let raw = "  origin/HEAD -> origin/main\n  origin/main\n  origin/feature/foo\n";
        let got = parse_origin_branches(raw);
        assert_eq!(got, vec!["main", "feature/foo"]);
    }

    #[test]
    fn parse_origin_branches_ignores_other_remotes_and_blanks() {
        // Only origin/* refs are kept; an upstream/* ref (other remote) is dropped.
        let raw = "origin/main\n\nupstream/main\norigin/dev\n";
        let got = parse_origin_branches(raw);
        assert_eq!(got, vec!["main", "dev"]);
    }

    #[test]
    fn parse_origin_branches_empty_input_is_empty() {
        assert!(parse_origin_branches("").is_empty());
    }

    #[tokio::test]
    async fn list_merge_sources_empty_for_non_repo() {
        // Token-less / no-clone → empty lists (graceful), never an error.
        let dir = std::env::temp_dir().join(format!("cam-upd-nonrepo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let got = list_merge_sources(&dir).await;
        assert!(got.local.is_empty());
        assert!(got.origin.is_empty());
    }

    // ── Update-branch: real git round-trip for clean + conflict paths ───────

    #[tokio::test]
    async fn merge_source_clean_then_conflict_path_selection() {
        let base = std::env::temp_dir().join(format!("cam-upd-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let g = |dir: &Path, args: &[&str]| {
            std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(dir)
                .args(args)
                .output()
                .expect("git runs")
        };
        g(&base, &["init", "-q", "-b", "main"]);
        g(&base, &["config", "user.email", "t@example.com"]);
        g(&base, &["config", "user.name", "Test"]);
        std::fs::write(base.join("f.txt"), "base\n").unwrap();
        g(&base, &["add", "."]);
        g(&base, &["commit", "-q", "-m", "init"]);

        // ── Clean merge: a source branch that touches a DIFFERENT file. ──
        g(&base, &["checkout", "-q", "-b", "clean-src"]);
        std::fs::write(base.join("other.txt"), "new\n").unwrap();
        g(&base, &["add", "."]);
        g(&base, &["commit", "-q", "-m", "add other"]);
        g(&base, &["checkout", "-q", "main"]);
        let outcome = merge_source(&base, "clean-src").await.unwrap();
        assert!(matches!(outcome, MergeOutcome::Clean(_)), "clean merge");
        assert!(!is_merge_in_progress(&base).await);

        // ── Conflicting merge: both branches change the SAME line of f.txt. ──
        std::fs::write(base.join("f.txt"), "main-change\n").unwrap();
        g(&base, &["add", "."]);
        g(&base, &["commit", "-q", "-m", "main edits f"]);
        g(&base, &["checkout", "-q", "-b", "conflict-src", "HEAD~2"]);
        std::fs::write(base.join("f.txt"), "branch-change\n").unwrap();
        g(&base, &["add", "."]);
        g(&base, &["commit", "-q", "-m", "branch edits f"]);
        g(&base, &["checkout", "-q", "main"]);
        let outcome = merge_source(&base, "conflict-src").await.unwrap();
        match outcome {
            MergeOutcome::Conflicts(paths) => {
                assert!(
                    paths.contains(&"f.txt".to_string()),
                    "f.txt conflicted: {paths:?}"
                );
            }
            MergeOutcome::Clean(_) => panic!("expected a conflict"),
        }
        assert!(
            is_merge_in_progress(&base).await,
            "mid-merge after conflict"
        );

        // ── Fail-closed: abort restores a clean (non-merging) tree. ──
        merge_abort(&base).await.unwrap();
        assert!(
            !is_merge_in_progress(&base).await,
            "abort cleared the merge"
        );

        // ── Hard error (unknown ref) is an Err, not a false conflict. ──
        let err = merge_source(&base, "no-such-branch").await;
        assert!(err.is_err(), "unknown ref errors");

        let _ = std::fs::remove_dir_all(&base);
    }

    // ── Per-UoW worktrees (Decision 1) ──────────────────────────────────────

    #[test]
    fn sanitize_branch_segment_encodes_slashes_and_unsafe_chars() {
        assert_eq!(
            sanitize_branch_segment("camerata/story-7"),
            "camerata__story-7"
        );
        assert_eq!(sanitize_branch_segment("feat/a/b"), "feat__a__b");
        // Alnum, dot, dash, underscore are preserved.
        assert_eq!(sanitize_branch_segment("v1.2_x-y"), "v1.2_x-y");
        // Other chars collapse to '-'.
        assert_eq!(sanitize_branch_segment("a b@c"), "a-b-c");
        // Distinct branch names stay distinct.
        assert_ne!(
            sanitize_branch_segment("feat/x"),
            sanitize_branch_segment("feat/y")
        );
        // Empty → a stable fallback segment (never an empty path).
        assert_eq!(sanitize_branch_segment(""), "uow");
    }

    /// Build a throwaway git repo with one commit on `main` and return its dir.
    #[cfg(test)]
    fn init_repo_with_commit(dir: &Path) {
        let g = |args: &[&str]| {
            std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(dir)
                .args(args)
                .output()
                .expect("git runs")
        };
        std::fs::create_dir_all(dir).unwrap();
        g(&["init", "-q", "-b", "main"]);
        g(&["config", "user.email", "t@example.com"]);
        g(&["config", "user.name", "Test"]);
        std::fs::write(dir.join("README.md"), "hi\n").unwrap();
        g(&["add", "."]);
        g(&["commit", "-q", "-m", "init"]);
    }

    /// Which branch a worktree dir currently has checked out (for assertions).
    #[cfg(test)]
    async fn branch_of(dir: &Path) -> String {
        let out = git(Some(dir), &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// THE CORE GUARANTEE (what's broken today): two UoWs on the SAME repo with DISTINCT
    /// branches each get their OWN worktree, BOTH branches checked out at once, no error.
    #[tokio::test]
    async fn two_uows_same_repo_distinct_branches_get_separate_worktrees() {
        let base = std::env::temp_dir().join(format!("cam-wt-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);

        let wt_a = ensure_uow_worktree(&clone, "camerata/story-a")
            .await
            .expect("worktree A created");
        let wt_b = ensure_uow_worktree(&clone, "camerata/story-b")
            .await
            .expect("worktree B created");

        // Distinct directories.
        assert_ne!(wt_a, wt_b, "each UoW gets its own worktree dir");
        assert!(is_git_repo(&wt_a) && is_git_repo(&wt_b));

        // BOTH branches are checked out simultaneously — the thing the shared clone can't do.
        assert_eq!(branch_of(&wt_a).await, "camerata/story-a");
        assert_eq!(branch_of(&wt_b).await, "camerata/story-b");

        let _ = std::fs::remove_dir_all(&base);
    }

    /// Re-resolving the SAME UoW returns the SAME worktree (idempotent — no duplicate add).
    #[tokio::test]
    async fn ensure_uow_worktree_is_idempotent() {
        let base = std::env::temp_dir().join(format!("cam-wt-idem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);

        let first = ensure_uow_worktree(&clone, "camerata/dup")
            .await
            .expect("first");
        let second = ensure_uow_worktree(&clone, "camerata/dup")
            .await
            .expect("second");
        assert_eq!(first, second, "same UoW resolves to the same worktree");

        // Exactly one worktree for this branch is registered (no duplicate `worktree add`).
        let listed = worktree_for_branch(&clone, "camerata/dup").await;
        assert_eq!(listed.as_deref(), Some(first.as_path()));

        let _ = std::fs::remove_dir_all(&base);
    }

    /// "Branch already checked out elsewhere" is handled gracefully: when a branch is live in
    /// an out-of-band worktree, `ensure_uow_worktree` returns THAT path instead of erroring.
    #[tokio::test]
    async fn branch_checked_out_elsewhere_is_reused_not_errored() {
        let base = std::env::temp_dir().join(format!("cam-wt-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);

        // Create the branch in a worktree OUTSIDE the `.camerata-worktrees` dir (out-of-band).
        let external = base.join("external-wt");
        let add = git(
            Some(&clone),
            &[
                "worktree",
                "add",
                "-b",
                "camerata/live",
                &external.to_string_lossy(),
            ],
        )
        .await
        .unwrap();
        assert!(
            add.status.success(),
            "external worktree: {}",
            stderr_of(&add)
        );

        // Resolving the UoW for the same branch must NOT error — it returns the existing path.
        let resolved = ensure_uow_worktree(&clone, "camerata/live")
            .await
            .expect("reuses existing worktree, no error");
        // Compare canonical forms: `git worktree list` reports resolved paths (macOS
        // `/var` → `/private/var`), and `ensure_uow_worktree` returns a stable canonical id.
        assert_eq!(
            resolved,
            canonical_or_self(external),
            "returns the already-checked-out worktree"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// A clone whose worktrees root holds another unit's uncommitted work (a sentinel file),
    /// plus a directory OUTSIDE the clone with its own sentinel.
    #[cfg(test)]
    fn clone_with_sentinels(tag: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("cam-wt-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);
        let other_unit = worktrees_root(&clone).join("camerata__other");
        std::fs::create_dir_all(&other_unit).unwrap();
        let other_work = other_unit.join("uncommitted.txt");
        std::fs::write(&other_work, "another unit's uncommitted work").unwrap();
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let outside_file = outside.join("precious.txt");
        std::fs::write(&outside_file, "outside the worktrees root").unwrap();
        (base, clone, other_work, outside_file)
    }

    /// SECURITY: a branch named `.` or `..` (or with a `..` segment) must be refused outright:
    /// it used to map to the worktrees root or its parent, so a stale-dir cleanup wiped every
    /// other unit's uncommitted work, or the agent worked in the shared clone itself.
    #[tokio::test]
    async fn escaping_branch_names_are_refused_and_nothing_is_deleted() {
        let (base, clone, other_work, outside_file) = clone_with_sentinels("escape");
        for branch in [".", "..", "a/../b", "../x", "x/..", "-rf", ""] {
            let res = ensure_uow_worktree(&clone, branch).await;
            assert!(res.is_err(), "branch {branch:?} must be refused");
            assert!(
                other_work.exists(),
                "branch {branch:?} must not delete other units' work"
            );
            assert!(outside_file.exists());
            assert!(clone.join(".git").exists());
            // Teardown with the same names is a no-op too.
            remove_uow_worktree(&clone, branch).await;
            assert!(other_work.exists(), "teardown of {branch:?} deleted work");
            assert!(clone.join("README.md").exists() || clone.join(".git").exists());
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The containment assertion holds on its own, whatever the validator accepts: `.`, `..`,
    /// the root itself and a path outside it are all refused; a real subdirectory passes.
    #[test]
    fn containment_check_refuses_dot_dotdot_root_and_outside_paths() {
        let (base, clone, _other, _outside_file) = clone_with_sentinels("contain");
        let root = worktrees_root(&clone);
        assert!(ensure_inside_worktrees_root(&clone, &root.join("camerata__other")).is_ok());
        for bad in [
            root.join("."),
            root.join(".."),
            root.clone(),
            clone.clone(),
            base.join("outside"),
            root.join("does-not-exist"),
        ] {
            assert!(
                ensure_inside_worktrees_root(&clone, &bad).is_err(),
                "{} must be refused",
                bad.display()
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// SECURITY: a worktree directory that is a symlink out of the root is never deleted
    /// through, and is never handed out as the unit's worktree.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlinked_worktree_directory_cannot_escape_the_root() {
        let (base, clone, other_work, outside_file) = clone_with_sentinels("symlink");
        let link = worktrees_root(&clone).join("camerata__escape");
        std::os::unix::fs::symlink(base.join("outside"), &link).unwrap();

        let res = ensure_uow_worktree(&clone, "camerata/escape").await;
        assert!(res.is_err(), "a symlinked target must be refused: {res:?}");
        assert!(outside_file.exists(), "the symlink target must survive");
        assert!(other_work.exists());

        // Even when the symlink points at a real git checkout, it is not handed out.
        std::fs::remove_file(&link).unwrap();
        let other_clone = base.join("other-clone");
        init_repo_with_commit(&other_clone);
        std::os::unix::fs::symlink(&other_clone, &link).unwrap();
        let res = ensure_uow_worktree(&clone, "camerata/escape").await;
        assert!(res.is_err(), "must not return an outside checkout: {res:?}");

        remove_uow_worktree(&clone, "camerata/escape").await;
        assert!(other_clone.join(".git").exists());
        assert!(outside_file.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A worktrees root that is itself a symlink out of the clone (a client repo can commit
    /// one) is refused rather than trusted.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_worktrees_root_that_resolves_outside_the_clone_is_refused() {
        let base = std::env::temp_dir().join(format!("cam-wt-rootlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);
        let outside = base.join("elsewhere");
        std::fs::create_dir_all(outside.join("camerata__stale")).unwrap();
        std::fs::write(outside.join("camerata__stale").join("f.txt"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, worktrees_root(&clone)).unwrap();

        let res = ensure_uow_worktree(&clone, "camerata/stale").await;
        assert!(res.is_err(), "{res:?}");
        assert!(outside.join("camerata__stale").join("f.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// remove + prune behave: removing a UoW worktree deregisters it and drops its dir;
    /// prune afterward leaves the clone consistent (no error, branch survives for the PR).
    #[tokio::test]
    async fn remove_and_prune_behave() {
        let base = std::env::temp_dir().join(format!("cam-wt-remove-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);

        let wt = ensure_uow_worktree(&clone, "camerata/teardown")
            .await
            .expect("created");
        assert!(wt.exists());

        remove_uow_worktree(&clone, "camerata/teardown").await;
        assert!(!wt.exists(), "worktree dir removed");
        // Deregistered: no worktree holds the branch anymore.
        assert!(worktree_for_branch(&clone, "camerata/teardown")
            .await
            .is_none());
        // The branch itself survives (it may still back a PR).
        let branch_exists = git(
            Some(&clone),
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "refs/heads/camerata/teardown",
            ],
        )
        .await
        .map(|o| o.status.success())
        .unwrap_or(false);
        assert!(
            branch_exists,
            "the branch is left intact after worktree removal"
        );

        // Re-creating after removal works again (and prune of an empty clone is a no-op).
        prune_worktrees(&clone).await;
        let again = ensure_uow_worktree(&clone, "camerata/teardown")
            .await
            .expect("re-created after removal");
        assert!(again.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    /// T2 (disk-buildup guardrail): tearing down the LAST live worktree for a clone
    /// prunes the clone's `.camerata-shared-target`, since
    /// `camerata_checks::janitor::should_prune_shared_target`'s "no live worktrees"
    /// branch fires unconditionally once this clone has zero worktrees left.
    #[tokio::test]
    async fn remove_uow_worktree_prunes_now_orphaned_shared_target() {
        let base = std::env::temp_dir().join(format!("cam-wt-t2-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);

        let wt = ensure_uow_worktree(&clone, "camerata/t2-prune")
            .await
            .expect("created");
        assert!(wt.exists());

        // Seed the shared target with real bytes, as a build would.
        let shared = shared_target_dir(&clone);
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("artifact.rlib"), vec![0u8; 4096]).unwrap();
        assert!(shared.exists());

        // This is the ONLY worktree for this clone — tearing it down leaves zero
        // live worktrees, so T2 must prune the now-orphaned shared target.
        remove_uow_worktree(&clone, "camerata/t2-prune").await;

        assert!(
            !shared.exists(),
            "shared target must be pruned once this clone has no live worktrees left"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// T2 must NOT prune the shared target while ANOTHER worktree for the SAME clone
    /// is still live — only tearing down the clone's LAST worktree triggers the
    /// "orphaned" prune branch.
    #[tokio::test]
    async fn remove_uow_worktree_does_not_prune_shared_target_while_a_sibling_worktree_is_live() {
        let base = std::env::temp_dir().join(format!("cam-wt-t2-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("clone");
        init_repo_with_commit(&clone);

        let _wt_a = ensure_uow_worktree(&clone, "camerata/t2-keep-a")
            .await
            .expect("created a");
        let _wt_b = ensure_uow_worktree(&clone, "camerata/t2-keep-b")
            .await
            .expect("created b");

        let shared = shared_target_dir(&clone);
        std::fs::create_dir_all(&shared).unwrap();
        // Small and fresh — under any reasonable cap/age default, so the ONLY reason
        // it would be pruned is the (false, here) "no live worktrees" branch.
        std::fs::write(shared.join("artifact.rlib"), vec![0u8; 16]).unwrap();

        // Tear down worktree A only — worktree B is still live for this clone.
        remove_uow_worktree(&clone, "camerata/t2-keep-a").await;

        assert!(
            shared.exists(),
            "shared target must survive while a sibling worktree is still live"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// `resolve_uow_worktree` honors the override path and threads through to a worktree.
    #[tokio::test]
    async fn resolve_uow_worktree_uses_override_clone() {
        let base = std::env::temp_dir().join(format!("cam-wt-resolve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("my-checkout");
        init_repo_with_commit(&clone);

        let resolved = resolve_uow_worktree(
            Some(&clone.to_string_lossy()),
            None,
            "acme/api",
            "camerata/story-1",
            None,
        )
        .await
        .expect("resolves a worktree from the override clone");
        assert!(
            resolved.starts_with(canonical_or_self(clone.clone())),
            "worktree nested under the clone"
        );
        assert_eq!(branch_of(&resolved).await, "camerata/story-1");

        // An unresolved repo (no override, no workspace root) yields None.
        let none = resolve_uow_worktree(None, None, "acme/api", "b", None).await;
        assert!(none.is_none());

        let _ = std::fs::remove_dir_all(&base);
    }

    /// `resolve_uow_worktree` refuses a repository outside the active project's list and makes
    /// no worktree for it; a listed repository (any letter case) and a project with no list
    /// resolve as before.
    #[tokio::test]
    async fn resolve_uow_worktree_refuses_a_repo_outside_the_active_project() {
        let base = std::env::temp_dir().join(format!("cam-wt-member-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let clone = base.join("my-checkout");
        init_repo_with_commit(&clone);
        let override_path = clone.to_string_lossy().into_owned();
        let project = vec!["other/web".to_string(), "other/db".to_string()];

        let refused = resolve_uow_worktree(
            Some(&override_path),
            None,
            "acme/api",
            "camerata/story-1",
            Some(&project),
        )
        .await;
        assert!(refused.is_none(), "{refused:?}");
        assert!(
            !worktrees_root(&clone).exists(),
            "a refused repo gets no worktree directory"
        );

        let own = vec!["Acme/API".to_string()];
        assert!(resolve_uow_worktree(
            Some(&override_path),
            None,
            "acme/api",
            "camerata/story-1",
            Some(&own),
        )
        .await
        .is_some());
        assert!(resolve_uow_worktree(
            Some(&override_path),
            None,
            "acme/api",
            "camerata/story-2",
            Some(&[]),
        )
        .await
        .is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    // ── Disk-safety unit tests (2026-06-22) ─────────────────────────────────

    /// `shared_target_dir` is a sibling of `.camerata-worktrees/` under the clone.
    #[test]
    fn shared_target_dir_is_sibling_of_worktrees_root() {
        let clone = Path::new("/Users/auditor/ws/acme/api");
        let target = shared_target_dir(clone);
        // Must live INSIDE the clone directory.
        assert!(target.starts_with(clone), "shared target under clone");
        // Must be `.camerata-shared-target`, NOT inside `.camerata-worktrees/`.
        assert_eq!(
            target.file_name().and_then(|n| n.to_str()),
            Some(".camerata-shared-target"),
            "correct dir name"
        );
        // Confirm it is a DIRECT child (one level), not nested inside worktrees.
        assert_eq!(
            target,
            clone.join(".camerata-shared-target"),
            "exact expected path"
        );
    }

    /// The derivation `worktree.parent().parent()` recovers the clone root for the
    /// canonical layout `<clone>/.camerata-worktrees/<branch>`.
    #[test]
    fn clone_derivation_from_worktree_path() {
        let clone = Path::new("/Users/auditor/ws/acme/api");
        let branch_dir = worktrees_root(clone).join("camerata__story-7");
        // Derive clone root: parent() → .camerata-worktrees, parent() → clone.
        let derived_clone = branch_dir.parent().and_then(|p| p.parent());
        assert_eq!(derived_clone, Some(clone), "clone root correctly recovered");

        // shared_target_dir derived from the worktree path must equal the one from clone.
        let derived_target = derived_clone.map(shared_target_dir);
        assert_eq!(derived_target, Some(shared_target_dir(clone)));
    }

    /// `has_headroom` is a pure decision function: available >= min → true.
    #[test]
    fn has_headroom_is_true_when_available_meets_threshold() {
        assert!(has_headroom(
            10 * 1024 * 1024 * 1024,
            10 * 1024 * 1024 * 1024
        ));
        assert!(has_headroom(
            20 * 1024 * 1024 * 1024,
            10 * 1024 * 1024 * 1024
        ));
        assert!(has_headroom(u64::MAX, 0));
    }

    /// `has_headroom` returns false when available < min (the guard must fire).
    #[test]
    fn has_headroom_is_false_when_below_threshold() {
        assert!(!has_headroom(0, 1));
        assert!(!has_headroom(
            5 * 1024 * 1024 * 1024,
            10 * 1024 * 1024 * 1024
        ));
        assert!(!has_headroom(131 * 1024 * 1024, 10 * 1024 * 1024 * 1024)); // incident: 131 MB free
    }

    /// A fresh, EMPTY, isolated subdirectory (never the raw system temp root) for the
    /// disk-headroom tests below. `ensure_disk_headroom` now (T4, the janitor's
    /// reclaim-then-recheck-then-block upgrade) walks `path` for Zone-B candidates on
    /// a shortfall via `camerata_checks::janitor::scan_zone_b`; pointing that walk at
    /// the bare `std::env::temp_dir()` would sweep every OTHER test's leftover
    /// fixtures living as siblings in the same OS temp root, which is both slow and
    /// nondeterministic. A dedicated empty subdir keeps these tests bounded and
    /// hermetic, matching the convention every other test in this module already
    /// uses (`std::env::temp_dir().join("cam-...-{pid}")`).
    fn isolated_empty_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cam-headroom-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `ensure_disk_headroom` returns `Ok(())` when space is sufficient (simulated via
    /// a path with real free space and a min of 0).
    #[test]
    fn ensure_disk_headroom_passes_at_zero_minimum() {
        // Any real path with 0 minimum always has headroom.
        let tmp = isolated_empty_dir("zero-min");
        assert!(ensure_disk_headroom(&tmp, 0).is_ok());
    }

    /// `ensure_disk_headroom` returns `Err` when min exceeds any conceivable free space.
    #[test]
    fn ensure_disk_headroom_fails_when_min_exceeds_free_space() {
        let tmp = isolated_empty_dir("max-min");
        // u64::MAX bytes required — no disk can satisfy this, and this dir is EMPTY
        // (no Zone-A scratch, no Zone-B candidates), so reclaim finds nothing and the
        // guard still bails.
        assert!(ensure_disk_headroom(&tmp, u64::MAX).is_err());
    }

    /// The error message from `ensure_disk_headroom` names free / required amounts
    /// and includes actionable remediation text.
    #[test]
    fn ensure_disk_headroom_error_is_actionable() {
        let tmp = isolated_empty_dir("actionable");
        let err = ensure_disk_headroom(&tmp, u64::MAX).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("insufficient disk headroom"),
            "names problem: {msg}"
        );
        assert!(msg.contains("GB free"), "states free space: {msg}");
        assert!(msg.contains("reclaim space"), "gives remediation: {msg}");
    }

    /// T4 end-to-end (disk-buildup guardrail): `ensure_disk_headroom` RECLAIMS this
    /// clone's Zone-A scratch (an orphaned, unregistered `.camerata-worktrees/*`
    /// entry, plus a `.camerata-shared-target`) BEFORE giving up, using the real
    /// filesystem (no injected seam needed at this layer — the pure
    /// reclaim-then-recheck-then-block DECISION logic is already exhaustively unit
    /// tested with an injected seam in `camerata_checks::janitor::tests`; this test
    /// instead proves the real wiring actually reaches and executes the reclaim,
    /// not just that the pure function would decide to). `min_bytes = u64::MAX`
    /// guarantees the guard still bails (no real disk has that much free space), so
    /// this asserts the STILL-INSUFFICIENT-AFTER-RECLAIM branch — but with REAL
    /// bytes having been reclaimed, which the message must report.
    #[test]
    fn ensure_disk_headroom_reclaims_zone_a_scratch_before_blocking() {
        let clone = isolated_empty_dir("t4-reclaim");
        // Make `clone` a real git repo so the janitor's git-worktree-list query
        // succeeds and the orphan is genuinely unregistered (not just "unknown").
        assert!(std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(&clone)
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success());

        // An orphaned worktree entry: a directory under `.camerata-worktrees` that
        // is NOT a registered git worktree (simulating a crash leftover).
        let worktrees = clone.join(".camerata-worktrees");
        let orphan = worktrees.join("stray-from-a-crash");
        std::fs::create_dir_all(&orphan).unwrap();
        std::fs::write(orphan.join("leftover.o"), vec![0u8; 4096]).unwrap();

        // A shared-target dir with real bytes in it.
        let shared = shared_target_dir(&clone);
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("artifact.rlib"), vec![0u8; 8192]).unwrap();

        let err = ensure_disk_headroom(&clone, u64::MAX).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("reclaimed") && msg.contains("GB of Camerata scratch first"),
            "must report that real Zone-A bytes were reclaimed before blocking: {msg}"
        );
        assert!(
            !orphan.exists(),
            "the orphaned worktree dir must actually be gone"
        );
        assert!(
            !shared.exists(),
            "the shared-target dir must actually be gone"
        );
    }

    /// T4's Zone-B inventory: when reclaiming this clone's OWN Zone-A scratch isn't
    /// enough, the bail message names this clone's Zone-B (host repo) candidates —
    /// sized, with a `rm -rf` remedy — and NEVER deletes them.
    #[test]
    fn ensure_disk_headroom_still_insufficient_names_zone_b_candidates_never_deletes() {
        let clone = isolated_empty_dir("t4-zone-b");
        assert!(std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(&clone)
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success());
        std::fs::write(clone.join(".gitignore"), "/target\n").unwrap();
        let target = clone.join("target");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("big.rlib"), vec![0u8; 1024]).unwrap();

        let err = ensure_disk_headroom(&clone, u64::MAX).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("never auto-deleted"),
            "names the Zone-B inventory: {msg}"
        );
        assert!(
            msg.contains("target"),
            "names the specific candidate dir: {msg}"
        );
        assert!(
            msg.contains("rm -rf"),
            "gives a concrete remedy command: {msg}"
        );
        assert!(target.exists(), "Zone B must NEVER be auto-deleted");
        assert!(target.join("big.rlib").exists());
    }

    /// `parse_disk_headroom_gb` returns the default bytes when env var is absent (None).
    #[test]
    fn disk_headroom_threshold_falls_back_to_default() {
        // Tests drive the pure parse function, not the env-reading wrapper, to avoid
        // races on the shared process environment when tests run in parallel.
        assert_eq!(
            parse_disk_headroom_gb(None, MIN_DISK_HEADROOM_BYTES),
            MIN_DISK_HEADROOM_BYTES
        );
    }

    /// `parse_disk_headroom_gb` converts a "5" override to 5 GiB in bytes.
    #[test]
    fn disk_headroom_threshold_respects_env_override() {
        let threshold = parse_disk_headroom_gb(Some("5"), MIN_DISK_HEADROOM_BYTES);
        assert_eq!(
            threshold,
            5 * 1024 * 1024 * 1024,
            "5 GB from env var override"
        );
    }

    /// `parse_disk_headroom_gb` falls back to default on non-numeric input.
    #[test]
    fn disk_headroom_threshold_falls_back_on_invalid_input() {
        assert_eq!(
            parse_disk_headroom_gb(Some("not-a-number"), MIN_DISK_HEADROOM_BYTES),
            MIN_DISK_HEADROOM_BYTES
        );
    }

    // Tests for snapshot_worktree
    #[tokio::test]
    async fn snapshot_worktree_noop_on_clean_tree() {
        let dir = std::env::temp_dir().join(format!("cam-snap-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Init git repo with an initial commit.
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["init"])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["config", "user.email", "t@t.com"])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["config", "user.name", "T"])
            .current_dir(&dir)
            .output()
            .await;
        std::fs::write(dir.join("README.md"), "hello").unwrap();
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["add", "."])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["commit", "-m", "init"])
            .current_dir(&dir)
            .output()
            .await;
        // Tree is clean — snapshot should be a no-op.
        let result = snapshot_worktree(&dir, "test-task").await.unwrap();
        assert!(result.is_none(), "clean tree must return None (no-op)");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn snapshot_worktree_commits_dirty_tree() {
        let dir = std::env::temp_dir().join(format!("cam-snap-dirty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["init"])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["config", "user.email", "t@t.com"])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["config", "user.name", "T"])
            .current_dir(&dir)
            .output()
            .await;
        std::fs::write(dir.join("README.md"), "hello").unwrap();
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["add", "."])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["commit", "-m", "init"])
            .current_dir(&dir)
            .output()
            .await;
        // Dirty: write a new file without committing.
        std::fs::write(dir.join("new.rs"), "fn main() {}").unwrap();
        let result = snapshot_worktree(&dir, "my-task").await.unwrap();
        // Should have made a commit (result is not None).
        // (SHA may or may not be parseable from git output depending on format, but commit happened.)
        let _ = result; // we just check no error
                        // Verify the new file is now committed (git status clean).
        let status = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["status", "--porcelain"])
            .current_dir(&dir)
            .output()
            .await
            .unwrap();
        assert!(
            status.stdout.is_empty(),
            "tree must be clean after snapshot"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn snapshot_worktree_commit_message_contains_task() {
        let dir = std::env::temp_dir().join(format!("cam-snap-msg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["init"])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["config", "user.email", "t@t.com"])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["config", "user.name", "T"])
            .current_dir(&dir)
            .output()
            .await;
        std::fs::write(dir.join("f.txt"), "a").unwrap();
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["add", "."])
            .current_dir(&dir)
            .output()
            .await;
        let _ = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["commit", "-m", "init"])
            .current_dir(&dir)
            .output()
            .await;
        // Make dirty.
        std::fs::write(dir.join("f.txt"), "b").unwrap();
        let _ = snapshot_worktree(&dir, "dev-implement iteration 2")
            .await
            .unwrap();
        // Verify commit message.
        let log = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["log", "-1", "--pretty=%s"])
            .current_dir(&dir)
            .output()
            .await
            .unwrap();
        let msg = String::from_utf8_lossy(&log.stdout);
        assert!(
            msg.contains("camerata: snapshot dev-implement iteration 2"),
            "commit msg must contain task label; got: {msg}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── init_repo_with_initial_commit / set_origin (create-app flow, Part 2) ───────

    /// `init_repo_with_initial_commit` turns a bare directory (no prior git history)
    /// into a clean repo with one commit, WITHOUT relying on any global
    /// `user.name`/`user.email` config — it sets a local bot identity itself, so this
    /// must succeed even in an environment with no global git config at all (which is
    /// exactly why the function sets it explicitly rather than assuming it exists).
    #[tokio::test]
    async fn init_repo_with_initial_commit_succeeds_with_no_global_git_identity() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("README.md"), "hello").unwrap();

        init_repo_with_initial_commit(dir.path(), "Initial scaffold (Camerata)")
            .await
            .expect("init + commit must succeed even with no global git identity");

        let status = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["status", "--porcelain"])
            .current_dir(dir.path())
            .output()
            .await
            .unwrap();
        assert!(
            status.stdout.is_empty(),
            "tree must be clean after the initial commit"
        );

        let log = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["log", "-1", "--pretty=%s"])
            .current_dir(dir.path())
            .output()
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&log.stdout).contains("Initial scaffold (Camerata)"));

        let branch = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(dir.path())
            .output()
            .await
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&branch.stdout).trim(), "main");
    }

    /// `set_origin` points `origin` at the TOKENLESS URL — the token must never land
    /// in `.git/config`, even though the create-app flow that calls this has a real
    /// token in hand for the (separate, transient) push step.
    #[tokio::test]
    async fn set_origin_persists_the_tokenless_url() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("README.md"), "hello").unwrap();
        init_repo_with_initial_commit(dir.path(), "init")
            .await
            .expect("init + commit");

        set_origin(dir.path(), "acme/my-app")
            .await
            .expect("set_origin");

        let remote = tokio::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["remote", "get-url", "origin"])
            .current_dir(dir.path())
            .output()
            .await
            .unwrap();
        let url = String::from_utf8_lossy(&remote.stdout).trim().to_string();
        assert_eq!(url, "https://github.com/acme/my-app.git");
        assert!(
            !url.contains('@'),
            "persisted origin must carry no credentials"
        );
    }

    // ── Link-existing-clone origin validation (readiness-gate ADR) ──────────────────

    #[test]
    fn origin_matches_repo_normalizes_https_and_ssh_and_git_suffix() {
        // https, with and without a trailing `.git` / slash.
        assert!(origin_matches_repo(
            "https://github.com/me/api.git",
            "me/api"
        ));
        assert!(origin_matches_repo("https://github.com/me/api", "me/api"));
        assert!(origin_matches_repo("https://github.com/me/api/", "me/api"));
        // ssh form, with and without `.git`.
        assert!(origin_matches_repo("git@github.com:me/api.git", "me/api"));
        assert!(origin_matches_repo("git@github.com:me/api", "me/api"));
        // Case-insensitive on the whole owner/repo.
        assert!(origin_matches_repo(
            "https://github.com/Me/API.git",
            "me/api"
        ));
        assert!(origin_matches_repo("git@github.com:ME/Api", "me/API"));
    }

    #[test]
    fn origin_matches_repo_rejects_different_repo_and_non_github() {
        // A DIFFERENT repo must not match — this is the guard against linking the wrong folder.
        assert!(!origin_matches_repo(
            "https://github.com/me/other.git",
            "me/api"
        ));
        assert!(!origin_matches_repo(
            "git@github.com:someone/api.git",
            "me/api"
        ));
        // Non-GitHub / unparseable remotes never match.
        assert!(!origin_matches_repo(
            "https://gitlab.com/me/api.git",
            "me/api"
        ));
        assert!(!origin_matches_repo("not-a-url", "me/api"));
        assert!(!origin_matches_repo("", "me/api"));
    }

    /// Build a throwaway git repo with a specific `origin` remote URL (no commit needed —
    /// validation only reads `remote.origin.url`).
    #[cfg(test)]
    fn init_repo_with_origin(dir: &Path, origin: &str) {
        let g = |args: &[&str]| {
            std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(dir)
                .args(args)
                .output()
                .expect("git runs")
        };
        std::fs::create_dir_all(dir).unwrap();
        g(&["init", "-q", "-b", "main"]);
        g(&["remote", "add", "origin", origin]);
    }

    #[tokio::test]
    async fn validate_link_target_accepts_matching_origin_https_and_ssh() {
        let base = std::env::temp_dir().join(format!("cam-link-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        // https origin with `.git` suffix → matches the bare `owner/repo`.
        let https = base.join("https");
        init_repo_with_origin(&https, "https://github.com/me/api.git");
        assert!(
            validate_link_target(&https, "me/api").await.is_ok(),
            "an https clone of me/api must validate"
        );

        // ssh origin (no `.git`) → also matches after normalization.
        let ssh = base.join("ssh");
        init_repo_with_origin(&ssh, "git@github.com:me/api");
        assert!(
            validate_link_target(&ssh, "me/api").await.is_ok(),
            "an ssh clone of me/api must validate (ssh vs https normalization)"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn validate_link_target_rejects_mismatched_origin() {
        let base = std::env::temp_dir().join(format!("cam-link-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("clone");
        // A clone of a DIFFERENT repo.
        init_repo_with_origin(&dir, "https://github.com/me/other.git");
        let err = validate_link_target(&dir, "me/api")
            .await
            .expect_err("a mismatched origin must be rejected");
        assert!(
            err.contains("me/other"),
            "the error names the actual origin so the user sees why; got: {err}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn validate_link_target_rejects_non_git_folder() {
        let base = std::env::temp_dir().join(format!("cam-link-nogit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        // A plain folder, not a git clone.
        let err = validate_link_target(&base, "me/api")
            .await
            .expect_err("a non-git folder must be rejected");
        assert!(
            err.contains("not a git clone"),
            "the error explains it is not a git clone; got: {err}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    // ── Bug regression: repo_resolution must be case-insensitive on origin (Bug 1) ─────────────
    //
    // `validate_link_target` accepts a link when the folder's origin casing DIFFERS from the stored
    // project identity (e.g. stored `Owner/Repo`, origin `owner/repo`), because it uses
    // `eq_ignore_ascii_case`. Before the fix, `repo_resolution` used `==` (case-sensitive), so a
    // successfully-linked repo would still fail the resolution check and leave the project stuck
    // Unlinked/Partial (paused) forever. This test is the regression guard.
    #[tokio::test]
    async fn repo_resolution_resolved_when_origin_casing_differs_from_stored_repo() {
        let base = std::env::temp_dir().join(format!("cam-res-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("clone");

        // Clone whose origin uses LOWER-CASE `owner/repo` (what GitHub actually stores).
        init_repo_with_origin(&dir, "https://github.com/owner/repo.git");

        // But the project stores the identity with UPPER-CASE `Owner/Repo` (e.g. typed by the
        // user or imported from a GitHub API response that preserves display casing).
        let stored_repo = "Owner/Repo";

        let resolution = repo_resolution(
            Some(&dir.to_string_lossy()),
            None, // no workspace root — use the explicit override path
            stored_repo,
        )
        .await;

        assert!(
            resolution.resolved,
            "repo_resolution must resolve when origin casing differs from stored identity; reason: {}",
            resolution.reason
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    // ── Override-aware checkout_status_resolved (issue #38) ─────────────────────────────────────
    //
    // The Workspace status handler used to check only the DERIVED path
    // `<workspace_root>/<owner>/<repo>`, so a clone at a non-standard path was reported "not
    // cloned" forever. `checkout_status_resolved` resolves via the per-repo override first.

    #[tokio::test]
    async fn resolved_status_reports_cloned_via_override_matching_origin() {
        let base = std::env::temp_dir().join(format!("cam-rstat-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // A clone of me/api at a FLAT, non-`<owner>/<repo>` path.
        let dir = base.join("flat-checkout");
        init_repo_with_origin(&dir, "https://github.com/me/api.git");

        let st = checkout_status_resolved(
            Some(&dir.to_string_lossy()),
            None, // no workspace root — resolve purely via the override
            "me/api",
        )
        .await;

        assert!(
            st.cloned,
            "an override pointing at a real matching checkout must report cloned; detail: {}",
            st.detail
        );
        assert_eq!(
            st.path,
            dir.to_string_lossy(),
            "the reported path must be the resolved override path, not the derived one"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn resolved_status_not_cloned_when_override_points_at_wrong_origin() {
        let base = std::env::temp_dir().join(format!("cam-rstat-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("other-checkout");
        // A git checkout, but of a DIFFERENT repo.
        init_repo_with_origin(&dir, "https://github.com/me/other.git");

        let st = checkout_status_resolved(Some(&dir.to_string_lossy()), None, "me/api").await;

        assert!(
            !st.cloned,
            "a git folder with the wrong origin must NOT count as cloned"
        );
        assert!(
            st.detail.contains("me/other") || st.detail.contains("different repo"),
            "the detail must explain it's a different repo; got: {}",
            st.detail
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn resolved_status_does_not_error_when_no_workspace_root_but_override_resolves() {
        // Regression for the relaxed error: with NO workspace root, a per-repo override still
        // resolves and reports cloned (the old handler hard-errored the whole endpoint here).
        let base = std::env::temp_dir().join(format!("cam-rstat-noroot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("checkout");
        init_repo_with_origin(&dir, "https://github.com/me/api.git");

        let st = checkout_status_resolved(Some(&dir.to_string_lossy()), None, "me/api").await;
        assert!(
            st.cloned,
            "override must resolve with no workspace root; detail: {}",
            st.detail
        );

        // And with NEITHER an override NOR a workspace root: not-cloned with a helpful reason,
        // never a panic/error.
        let none = checkout_status_resolved(None, None, "me/api").await;
        assert!(!none.cloned);
        assert!(
            none.detail.contains("no local path"),
            "detail should guide the user to link a folder; got: {}",
            none.detail
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    // ── Inspecting a folder that is not on GitHub ────────────────────────────────────────

    #[test]
    fn a_non_github_name_comes_from_the_origin_path_or_the_folder() {
        let folder = Path::new("/Users/auditor/clients/Billing Service");
        assert_eq!(
            non_github_name(Some("https://gitlab.com/acme/api.git"), folder).as_deref(),
            Some("non_github/acme-api")
        );
        assert_eq!(
            non_github_name(Some("git@git.example.org:team/sub/api.git"), folder).as_deref(),
            Some("non_github/team-sub-api")
        );
        // No origin: the folder's own name, with the space made safe.
        assert_eq!(
            non_github_name(None, folder).as_deref(),
            Some("non_github/Billing-Service")
        );
        // Nothing usable left.
        assert_eq!(non_github_name(None, Path::new("/")), None);
        // Every name it makes is a valid repository name.
        for name in [
            non_github_name(Some("https://gitlab.com/a/b.git"), folder),
            non_github_name(None, folder),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                camerata_api_types::uow::validate_repo_name(&name).is_ok(),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn a_folder_with_no_origin_is_added_for_inspection_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("internal-tool");
        std::fs::create_dir_all(&dir).unwrap();
        let init = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(&dir)
            .args(["init", "-q", "-b", "main"])
            .output()
            .unwrap();
        assert!(init.status.success());
        let found = detect_inspection_repo(&dir).await.expect("accepted");
        assert_eq!(found.name, "non_github/internal-tool");
        assert!(!found.github);
        let note = found.note.expect("says what is limited");
        assert!(note.contains("GitHub repositories only"), "{note}");
        assert!(!note.contains('\u{2014}'), "no em dash: {note}");
    }

    #[tokio::test]
    async fn a_folder_on_another_host_is_added_for_inspection_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("checkout");
        init_repo_with_origin(
            &dir,
            "https://x-access-token:secret@gitlab.com/acme/api.git",
        );
        let found = detect_inspection_repo(&dir).await.expect("accepted");
        assert_eq!(found.name, "non_github/acme-api");
        assert!(!found.github);
        let note = found.note.unwrap();
        assert!(note.contains("gitlab.com/acme/api"), "{note}");
        assert!(
            !note.contains("secret"),
            "a credential in the URL is never shown: {note}"
        );
    }

    #[tokio::test]
    async fn a_github_folder_is_identified_as_before() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("checkout");
        init_repo_with_origin(&dir, "git@github.com:acme/api.git");
        let found = detect_inspection_repo(&dir).await.expect("accepted");
        assert_eq!(found.name, "acme/api");
        assert!(found.github);
        assert!(found.note.is_none());
    }

    #[tokio::test]
    async fn a_folder_that_is_not_a_repository_is_still_refused() {
        let root = tempfile::tempdir().unwrap();
        let err = detect_inspection_repo(root.path())
            .await
            .expect_err("not a repo");
        assert!(err.contains("not a git repository"), "{err}");
    }

    /// Push, pull, fetch and pull requests stay GitHub-only: for a `non_github/...` repo they
    /// refuse in plain words, before any command runs and before any token is used.
    #[tokio::test]
    async fn network_operations_refuse_a_repo_that_is_not_on_github() {
        let dir = tempfile::tempdir().unwrap();
        let repo = "non_github/acme-api";
        assert!(is_non_github_repo(repo));
        assert!(!is_non_github_repo("acme/api"));
        // An owner that merely looks similar is a real GitHub owner.
        assert!(!is_non_github_repo("non-github/acme-api"));
        let own = crate::project::ProjectStore::with_internal_repos_for_test(&[repo]);
        let errs = [
            push_branch(&own, dir.path(), repo, "main", "tok")
                .await
                .unwrap_err(),
            pull_branch(dir.path(), repo, "main", "tok")
                .await
                .map(|_| ())
                .unwrap_err(),
            fetch_branch(dir.path(), repo, "main", "tok")
                .await
                .unwrap_err(),
            fetch_all(dir.path(), repo, "tok")
                .await
                .map(|_| ())
                .unwrap_err(),
            open_pr_with_base(&own, repo, "feat", None, "t", "b", "tok")
                .await
                .map(|_| ())
                .unwrap_err(),
            ship(&own, repo, "feat", "t", "b", dir.path(), "tok")
                .await
                .map(|_| ())
                .unwrap_err(),
        ];
        for e in errs {
            let msg = e.to_string();
            assert!(msg.contains("not on GitHub"), "{msg}");
        }
    }

    // ── A non_github/ repo resolves, so the readiness gate can pass ──────────────────────

    fn git_init(dir: &Path, origin: Option<&str>) {
        std::fs::create_dir_all(dir).unwrap();
        let g = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(dir)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
        };
        g(&["init", "-q", "-b", "main"]);
        if let Some(url) = origin {
            g(&["remote", "add", "origin", url]);
        }
    }

    #[tokio::test]
    async fn a_non_github_repo_resolves_when_its_folder_has_no_or_another_origin() {
        let root = tempfile::tempdir().unwrap();
        for (name, origin) in [
            ("none", None),
            ("gitlab", Some("https://gitlab.com/acme/api.git")),
        ] {
            let dir = root.path().join(name);
            git_init(&dir, origin);
            let path = dir.to_string_lossy().to_string();
            let res = repo_resolution(Some(&path), None, "non_github/acme-api").await;
            assert!(res.resolved, "{name}: {}", res.reason);
            assert!(validate_link_target(&dir, "non_github/acme-api")
                .await
                .is_ok());
            let status = checkout_status_resolved(Some(&path), None, "non_github/acme-api").await;
            assert!(status.cloned, "{name}: {}", status.detail);
            // The readiness gate sees a settled repo.
            assert_eq!(
                camerata_app_core::readiness::classify_readiness(&[res.resolved]),
                camerata_app_core::readiness::ProjectReadiness::Ready
            );
        }
    }

    #[tokio::test]
    async fn a_non_github_repo_does_not_resolve_to_a_github_clone_or_a_plain_folder() {
        let root = tempfile::tempdir().unwrap();
        let gh = root.path().join("gh");
        git_init(&gh, Some("https://github.com/acme/api.git"));
        let plain = root.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        for dir in [&gh, &plain] {
            let path = dir.to_string_lossy().to_string();
            let res = repo_resolution(Some(&path), None, "non_github/acme-api").await;
            assert!(!res.resolved, "{}", res.reason);
            assert!(validate_link_target(dir, "non_github/acme-api")
                .await
                .is_err());
        }
    }

    /// A GitHub repo is still matched on its origin, as before.
    #[tokio::test]
    async fn a_github_repo_still_needs_its_matching_origin() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("none");
        git_init(&dir, None);
        let path = dir.to_string_lossy().to_string();
        assert!(
            !repo_resolution(Some(&path), None, "acme/api")
                .await
                .resolved
        );
    }

    #[tokio::test]
    async fn clone_and_pull_refuse_a_non_github_repo_without_creating_anything() {
        let root = tempfile::tempdir().unwrap();
        let out = clone_or_pull(root.path(), "non_github/acme-api", "tok").await;
        assert!(!out.cloned);
        assert!(out.detail.contains("not on GitHub"), "{}", out.detail);
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
        let dir = root.path().join("non_github/acme-api");
        let out = refresh_resolved(&dir, "non_github/acme-api", "tok").await;
        assert!(out.detail.contains("not on GitHub"), "{}", out.detail);
    }
}
