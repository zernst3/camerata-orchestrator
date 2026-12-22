//! Talking to the repo's remote for a re-fetch: the full-history clone, the remote probe, the
//! one-commit fetch, and the plain-language classification of what fails.
//!
//! Every step runs in-process through gitoxide (`gix`), so the user's machine needs no git
//! (#587). HTTPS goes through reqwest and rustls with the ring provider, and certificates are
//! checked against the operating system's trust store. The one step that still starts a git
//! program is a remote that is a folder on this computer (a `file://` URL, which only tests and
//! [`GitRemotes`] overrides use): gitoxide reads it through `git-upload-pack`. See
//! [`crate::client_source::git_requirement`].
//!
//! No address here holds the token: it is the answer to the server's request for credentials
//! ([`crate::add_by_url::clone`], as in every other network step). The clone's files are checked
//! for it all the same, and every message about a failure is run through [`redact_token`] before
//! it is classified or shown. No step can stop to ask for a password.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::add_by_url::clone::{credentials_from, token_may_travel};
use crate::add_by_url::token_guard::Token;
use crate::add_by_url::update::leave_out_own_network_settings;
use crate::workspace::clean_url;

/// Where a repo's remote lives, with a seam for tests. Production resolves every repo to its
/// GitHub HTTPS URL; a test maps a repo to a local `file://` bare
/// repository instead (and may declare a GitHub rename), so nothing touches the network.
#[derive(Debug, Clone, Default)]
pub struct GitRemotes {
    urls: Arc<std::collections::HashMap<String, String>>,
    full_names: Arc<std::collections::HashMap<String, String>>,
}

impl GitRemotes {
    /// Map `repo` to `url` for every network git step.
    #[must_use]
    pub fn with_url(mut self, repo: &str, url: &str) -> Self {
        Arc::make_mut(&mut self.urls).insert(repo.to_ascii_lowercase(), url.to_string());
        self
    }

    /// Declare that GitHub now calls `repo` `full_name` (a rename), for tests.
    #[must_use]
    pub fn with_full_name(mut self, repo: &str, full_name: &str) -> Self {
        Arc::make_mut(&mut self.full_names)
            .insert(repo.to_ascii_lowercase(), full_name.to_string());
        self
    }

    /// The address a test mapped `repo` to, or `None` in the product (the caller then uses
    /// GitHub's own tokenless address). Never contains a token.
    pub fn override_url(&self, repo: &str) -> Option<String> {
        self.urls.get(&repo.to_ascii_lowercase()).cloned()
    }

    /// The URL to run network git steps against: the override, else GitHub's.
    pub fn fetch_url(&self, repo: &str) -> String {
        self.override_url(repo).unwrap_or_else(|| clean_url(repo))
    }

    /// What GitHub currently calls `repo` (`owner/name`), or `None` when it cannot be learned.
    /// A repo that was renamed answers its NEW name: git clones through GitHub's redirect without
    /// saying so, the API does not.
    pub async fn current_full_name(&self, repo: &str, token: &str) -> Option<String> {
        if !self.urls.is_empty() || !self.full_names.is_empty() {
            // Sandboxed (tests): never the network.
            return self.full_names.get(&repo.to_ascii_lowercase()).cloned();
        }
        let client = reqwest::Client::builder()
            .user_agent("camerata")
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .ok()?;
        let resp = client
            .get(format!("https://api.github.com/repos/{repo}"))
            .bearer_auth(token)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let json: serde_json::Value = resp.json().await.ok()?;
        json.get("full_name")
            .and_then(|n| n.as_str())
            .map(str::to_string)
    }
}

/// `Some(new)` when GitHub's current name differs from the name the project records
/// (case-insensitively: GitHub names are case-insensitive).
pub fn renamed_to(project_repo: &str, current: Option<&str>) -> Option<String> {
    let current = current?.trim();
    (!current.is_empty() && !current.eq_ignore_ascii_case(project_repo.trim()))
        .then(|| current.to_string())
}

/// Why a network git step failed, in the operator's terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefetchError {
    /// GitHub rejected the credentials.
    AuthFailed,
    /// The repository is not visible to this token (deleted, renamed away, or private).
    RepoNotFound,
    /// Anything else: DNS, TLS, timeouts, or git's own message (trimmed, token removed).
    Network(String),
}

/// Remove the token from git's output: an address that holds it (an old clone's) becomes the
/// clean one, and any remaining occurrence of the token itself is masked.
pub fn redact_token(text: &str, repo: &str, token: &str) -> String {
    let mut out = text.to_string();
    if !token.is_empty() {
        let with_token = format!("https://x-access-token:{token}@github.com/{repo}.git");
        out = out.replace(&with_token, &clean_url(repo));
        out = out.replace(token, "[token]");
    }
    out
}

/// Classify a failure message (ALREADY redacted by [`redact_token`]) from a clone, fetch or
/// probe: what gitoxide reports, and git's own wording, which a `file://` remote's
/// `git-upload-pack` and GitHub's server messages still use.
pub fn classify_git_failure(stderr: &str) -> RefetchError {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("authentication failed")
        || lower.contains("could not read username")
        || lower.contains("invalid username or token")
        || lower.contains("bad credentials")
        || lower.contains("terminal prompts disabled")
        || lower.contains("received http status 401")
        || lower.contains("received http status 403")
        || lower.contains("no credentials were returned")
    {
        return RefetchError::AuthFailed;
    }
    if lower.contains("repository not found")
        || (lower.contains("repository '") && lower.contains("not found"))
        || lower.contains("received http status 404")
    {
        return RefetchError::RepoNotFound;
    }
    RefetchError::Network(stderr.trim().to_string())
}

/// The fetch refspec of the full-history clone: EVERY branch, as `git clone` records it. A clone
/// whose recorded refspec is anything else is refused (see [`clone_full_from`]).
pub const FULL_CLONE_REFSPEC: &str = "+refs/heads/*:refs/remotes/origin/*";

/// The history depth of the full-history clone: unchanged, which for a new clone is the WHOLE
/// history (no depth limit, no partial filter). Spelled out, and asserted by a test, so the
/// intent is in one place.
pub fn full_clone_shallow() -> gix::remote::fetch::Shallow {
    gix::remote::fetch::Shallow::NoChange
}

/// Make rustls' ring provider the process default once. gitoxide's HTTPS client is built without
/// a provider of its own (crates/server/Cargo.toml says why) and would stop without one.
pub(super) fn ensure_tls_provider() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        // Err means another part of the process installed a provider first, which serves too.
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// The token as the answer to a request for credentials from `url`, or none for an address it may
/// not travel to.
fn token_for(url: &str, secret: &str) -> Option<Token> {
    Token::new(secret).filter(|_| token_may_travel(url))
}

/// Set when the future that started a gitoxide step is dropped, so the step stops at its next
/// check instead of running on unseen (what `kill_on_drop` did for the git commands).
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Run a blocking gitoxide step off the async runtime. The step gets the stop flag; its error is
/// the full message chain, not yet redacted.
async fn run_blocking<T: Send + 'static>(
    step: impl FnOnce(&AtomicBool) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    ensure_tls_provider();
    let stop = Arc::new(AtomicBool::new(false));
    let _guard = StopOnDrop(Arc::clone(&stop));
    tokio::task::spawn_blocking(move || step(&stop))
        .await
        .map_err(|e| format!("the git step stopped: {}", crate::crash_text::of_join(&e)))?
}

/// The pre-flight line when the step against `url` still needs the system git and it is not
/// installed (a folder remote: see `git_requirement`), else `None`.
fn system_git_refusal(url: &str) -> Option<String> {
    use crate::client_source::git_requirement::{check, git_on_path, operations_for_remote};
    check(
        &operations_for_remote(url),
        git_on_path(std::env::var_os("PATH").as_deref()),
    )
    .err()
}

/// Every message in a gitoxide error, outermost first, as one text to classify and show.
fn chain(e: &gix::Error) -> String {
    format!("{e:?}")
}

/// Clone `repo` into `dir` with its FULL history (`secret` is the token whose traces must not
/// survive, and `source_url` is where to clone from). The origin is rewritten to the tokenless
/// GitHub URL straight away, the reflog is scrubbed of the secret, and `.git/config` is checked
/// for it afterwards.
pub async fn clone_full_from(
    source_url: &str,
    repo: &str,
    dir: &Path,
    secret: &str,
) -> Result<(), RefetchError> {
    if let Some(why) = system_git_refusal(source_url) {
        return Err(RefetchError::Network(why));
    }
    let url = source_url.to_string();
    let dest = dir.to_path_buf();
    let token = token_for(source_url, secret);
    run_blocking(move |stop| clone_blocking(&url, &dest, token, stop))
        .await
        .map_err(|text| classify_git_failure(&redact_token(&text, repo, secret)))?;
    // Scrub the token from origin so it never persists on disk.
    set_origin_url(dir, &clean_url(repo))
        .map_err(|text| RefetchError::Network(redact_token(&text, repo, secret)))?;
    if !secret.is_empty() {
        scrub_reflogs(dir, repo, secret)
            .map_err(|text| RefetchError::Network(redact_token(&text, repo, secret)))?;
        let config = tokio::fs::read_to_string(dir.join(".git").join("config"))
            .await
            .unwrap_or_default();
        if config.contains(secret) {
            return Err(RefetchError::Network(
                "the clone's .git/config still contains the access token; the clone was kept \
                 but should be removed"
                    .to_string(),
            ));
        }
    }
    Ok(())
}

/// The clone itself: every branch, the whole history, then the default branch checked out. A
/// failed clone removes what it wrote (gitoxide's own clean-up, as git's).
pub(super) fn clone_blocking(
    url: &str,
    dir: &Path,
    token: Option<Token>,
    stop: &AtomicBool,
) -> Result<(), String> {
    let dir = camerata_checks::repo_path::absolute_for_gix(dir)?;
    let asked_for = url.to_string();
    let mut prepare = gix::clone::PrepareFetch::new(
        url,
        &dir,
        gix::create::Kind::WithWorktree,
        gix::create::Options::default(),
        gix::open::Options::default(),
    )
    .map_err(|e| chain(&e))?
    .with_shallow(full_clone_shallow())
    .configure_connection(move |connection| {
        connection.set_credentials(credentials_from(token.clone(), &asked_for));
        Ok(())
    });
    let (mut checkout, _) = prepare
        .fetch_then_checkout(gix::progress::Discard, stop)
        .map_err(|e| chain(&e))?;
    let (cloned, _) = checkout
        .main_worktree(gix::progress::Discard, stop)
        .map_err(|e| chain(&e))?;
    // The whole point is every branch: refuse a clone that recorded anything narrower.
    let recorded: Vec<String> = cloned
        .find_remote("origin")
        .map_err(|e| chain(&e))?
        .refspecs(gix::remote::Direction::Fetch)
        .iter()
        .map(|spec| spec.to_ref().to_bstring().to_string())
        .collect();
    if recorded != [FULL_CLONE_REFSPEC] {
        return Err(format!(
            "the clone recorded the fetch refspec {recorded:?}, not every branch \
             ({FULL_CLONE_REFSPEC})"
        ));
    }
    Ok(())
}

/// Rewrite `remote.origin.url` in `dir`'s `.git/config` to `url`, replacing the file in one step.
fn set_origin_url(dir: &Path, url: &str) -> Result<(), String> {
    let path = dir.join(".git").join("config");
    let mut config =
        gix::config::File::from_path_no_includes(path.clone(), gix::config::Source::Local)
            .map_err(|e| format!("couldn't read the clone's .git/config: {e}"))?;
    config
        .set_raw_value_by("remote", Some("origin".into()), "url", url)
        .map_err(|e| format!("couldn't set the clone's origin: {e}"))?;
    let mut text = Vec::new();
    config
        .write_to(&mut text)
        .map_err(|e| format!("couldn't write the clone's .git/config: {e}"))?;
    let staged = path.with_extension("camerata-new");
    std::fs::write(&staged, &text)
        .and_then(|()| std::fs::rename(&staged, &path))
        .map_err(|e| format!("couldn't write the clone's .git/config: {e}"))
}

/// Replace every trace of `secret` in the clone's reflogs (gitoxide records `clone: from <url>`,
/// and the URL carries the token) with the redacted form.
fn scrub_reflogs(dir: &Path, repo: &str, secret: &str) -> Result<(), String> {
    let mut pending = vec![dir.join(".git").join("logs")];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                pending.push(path);
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if text.contains(secret) {
                std::fs::write(&path, redact_token(&text, repo, secret))
                    .map_err(|e| format!("couldn't scrub the clone's reflog: {e}"))?;
            }
        }
    }
    Ok(())
}

/// The remote's default branch and head, as `git ls-remote --symref <url> HEAD` reports them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteHead {
    pub default_branch: Option<String>,
    pub head_sha: String,
}

/// The remote's `HEAD` among the refs it advertised: the branch it names (when it is a branch)
/// and the commit it points at. `None` when there is no `HEAD` with a commit (an empty remote).
pub fn remote_head_from_refs(refs: &[gix::protocol::handshake::Ref]) -> Option<RemoteHead> {
    use gix::protocol::handshake::Ref;
    refs.iter().find_map(|r| match r {
        Ref::Symbolic {
            full_ref_name,
            target,
            object,
            ..
        } if full_ref_name == "HEAD" => Some(RemoteHead {
            default_branch: target
                .to_string()
                .strip_prefix("refs/heads/")
                .map(str::to_string),
            head_sha: object.to_string(),
        }),
        Ref::Direct {
            full_ref_name,
            object,
        } if full_ref_name == "HEAD" => Some(RemoteHead {
            default_branch: None,
            head_sha: object.to_string(),
        }),
        _ => None,
    })
}

/// Probe the remote for its default branch and head.
pub async fn probe_remote_from(
    source_url: &str,
    repo: &str,
    secret: &str,
) -> Result<RemoteHead, RefetchError> {
    if let Some(why) = system_git_refusal(source_url) {
        return Err(RefetchError::Network(why));
    }
    let url = source_url.to_string();
    let token = token_for(source_url, secret);
    let refs = run_blocking(move |_| probe_blocking(&url, token))
        .await
        .map_err(|text| classify_git_failure(&redact_token(&text, repo, secret)))?;
    remote_head_from_refs(&refs).ok_or_else(|| {
        RefetchError::Network("the remote did not report a default branch head".to_string())
    })
}

/// Ask the remote for its `HEAD` (and nothing is fetched). gitoxide talks to a remote from a
/// repository, so a throwaway one is made and removed afterwards.
pub(super) fn probe_blocking(
    url: &str,
    token: Option<Token>,
) -> Result<Vec<gix::protocol::handshake::Ref>, String> {
    let scratch =
        tempfile::TempDir::new().map_err(|e| format!("couldn't make a scratch folder: {e}"))?;
    camerata_checks::repo_path::keep_a_current_folder()?;
    let local = gix::init_bare(scratch.path()).map_err(|e| chain(&e))?;
    let remote = local
        .remote_at(url)
        .map_err(|e| chain(&e))?
        .with_refspecs(["HEAD"], gix::remote::Direction::Fetch)
        .map_err(|e| chain(&e))?;
    let (ref_map, _) = remote
        .connect(gix::remote::Direction::Fetch)
        .map_err(|e| chain(&e))?
        .with_credentials(credentials_from(token, url))
        .ref_map(gix::progress::Discard, Default::default())
        .map_err(|e| chain(&e))?;
    Ok(ref_map.remote_refs)
}

/// Fetch one commit by id from the remote (for the "inspected commit" target when the clone does
/// not already have it). Returns `false` when the remote does not serve it. No tags come with it.
pub async fn fetch_commit_from(
    dir: &Path,
    source_url: &str,
    sha: &str,
    repo: &str,
    secret: &str,
) -> bool {
    if !crate::client_source::git::is_full_sha(sha) {
        return false;
    }
    if let Some(why) = system_git_refusal(source_url) {
        tracing::warn!(error = %why, "the commit fetch needs git");
        return false;
    }
    let (dir, url, wanted) = (dir.to_path_buf(), source_url.to_string(), sha.to_string());
    let token = token_for(source_url, secret);
    match run_blocking(move |stop| fetch_blocking(&dir, &url, &wanted, token, stop)).await {
        Ok(have) => have,
        Err(text) => {
            tracing::warn!(error = %redact_token(&text, repo, secret), "the commit fetch failed");
            false
        }
    }
}

/// The fetch itself, then whether the commit is now in `dir`'s repository.
pub(super) fn fetch_blocking(
    dir: &Path,
    url: &str,
    sha: &str,
    token: Option<Token>,
    stop: &AtomicBool,
) -> Result<bool, String> {
    let id = gix::ObjectId::from_hex(sha.as_bytes()).map_err(|e| e.to_string())?;
    let dir = camerata_checks::repo_path::absolute_for_gix(dir)?;
    let mut local = gix::open(&dir).map_err(|e| chain(&e))?;
    leave_out_own_network_settings(&mut local);
    local
        .remote_at(url)
        .map_err(|e| chain(&e))?
        .with_fetch_tags(gix::remote::fetch::Tags::None)
        .with_refspecs([sha], gix::remote::Direction::Fetch)
        .map_err(|e| chain(&e))?
        .connect(gix::remote::Direction::Fetch)
        .map_err(|e| chain(&e))?
        .with_credentials(credentials_from(token, url))
        .prepare_fetch(gix::progress::Discard, Default::default())
        .map_err(|e| chain(&e))?
        .receive(gix::progress::Discard, stop)
        .map_err(|e| chain(&e))?;
    // Open again: the handle above may not see the pack it just wrote.
    Ok(gix::open(&dir).map_err(|e| chain(&e))?.has_object(id))
}

#[cfg(test)]
#[path = "remote_no_git_tests.rs"]
pub(crate) mod no_git_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_git::{bare_remote, git, push_commit};
    use tempfile::TempDir;

    const TOKEN: &str = "ghp_SECRETSECRETSECRETSECRETSECRET123456";

    #[test]
    fn redact_token_removes_authed_url_from_stderr() {
        let authed = format!("https://x-access-token:{TOKEN}@github.com/acme/app.git");
        let stderr =
            format!("fatal: unable to access '{authed}': Could not resolve host\nheader {TOKEN}");
        let clean = redact_token(&stderr, "acme/app", TOKEN);
        assert!(!clean.contains(TOKEN), "{clean}");
        assert!(clean.contains("https://github.com/acme/app.git"));
        assert_eq!(redact_token("nothing here", "acme/app", ""), "nothing here");
    }

    #[test]
    fn classify_git_failure_maps_auth_not_found_and_network() {
        let auth = [
            "remote: Invalid username or token. Password authentication is not supported for Git operations.\nfatal: Authentication failed for 'https://github.com/acme/app.git/'",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "remote: Bad credentials",
        ];
        for s in auth {
            assert_eq!(classify_git_failure(s), RefetchError::AuthFailed, "{s}");
        }
        assert_eq!(
            classify_git_failure(
                "remote: Repository not found.\nfatal: repository 'https://github.com/acme/app.git/' not found"
            ),
            RefetchError::RepoNotFound
        );
        let net = classify_git_failure(
            "fatal: unable to access 'https://github.com/acme/app.git/': Could not resolve host: github.com\n",
        );
        assert!(
            matches!(&net, RefetchError::Network(m) if m.contains("Could not resolve host")),
            "{net:?}"
        );
        assert!(matches!(
            classify_git_failure("  some other failure \n"),
            RefetchError::Network(m) if m == "some other failure"
        ));
    }

    #[test]
    fn classify_git_failure_maps_what_gitoxide_says() {
        // gitoxide reports the HTTP status, and a server that asked for credentials it was not
        // given, in its own words.
        let refused = [
            "Transport handshake failed\n\nCaused by:\n    2: Received HTTP status 401",
            "Received HTTP status 403",
            "No credentials were returned at all as if the credential helper isn't functioning unknowingly",
        ];
        for s in refused {
            assert_eq!(classify_git_failure(s), RefetchError::AuthFailed, "{s}");
        }
        assert_eq!(
            classify_git_failure(
                "Transport handshake failed\n\nCaused by:\n    2: Received HTTP status 404"
            ),
            RefetchError::RepoNotFound
        );
    }

    #[test]
    fn remote_probe_parses_symref_default_branch_and_head() {
        use gix::protocol::handshake::Ref;
        let oid = |c: &str| gix::ObjectId::from_hex(c.repeat(40).as_bytes()).unwrap();
        let symref = [
            Ref::Symbolic {
                full_ref_name: "HEAD".into(),
                target: "refs/heads/main".into(),
                tag: None,
                object: oid("a"),
            },
            Ref::Direct {
                full_ref_name: "refs/heads/main".into(),
                object: oid("a"),
            },
        ];
        assert_eq!(
            remote_head_from_refs(&symref),
            Some(RemoteHead {
                default_branch: Some("main".to_string()),
                head_sha: "a".repeat(40)
            })
        );
        // A remote whose HEAD is not a branch still has a head commit.
        let detached = [Ref::Direct {
            full_ref_name: "HEAD".into(),
            object: oid("b"),
        }];
        assert_eq!(
            remote_head_from_refs(&detached),
            Some(RemoteHead {
                default_branch: None,
                head_sha: "b".repeat(40)
            })
        );
        assert_eq!(remote_head_from_refs(&[]), None);
        // An empty remote: HEAD names a branch, but there is no commit.
        let unborn = [Ref::Unborn {
            full_ref_name: "HEAD".into(),
            target: "refs/heads/main".into(),
        }];
        assert_eq!(remote_head_from_refs(&unborn), None);
    }

    #[test]
    fn refetch_passes_no_depth_and_no_single_branch() {
        // No depth limit and no partial filter: the whole history.
        assert!(
            matches!(full_clone_shallow(), gix::remote::fetch::Shallow::NoChange),
            "{:?}",
            full_clone_shallow()
        );
        // Every branch, forced, into the remote-tracking namespace.
        let spec = gix::refspec::parse(
            FULL_CLONE_REFSPEC.into(),
            gix::refspec::parse::Operation::Fetch,
        )
        .unwrap();
        assert_eq!(
            spec.source().map(ToString::to_string).as_deref(),
            Some("refs/heads/*")
        );
        assert_eq!(
            spec.destination().map(ToString::to_string).as_deref(),
            Some("refs/remotes/origin/*")
        );
        assert!(FULL_CLONE_REFSPEC.starts_with('+'));
    }

    #[test]
    fn renamed_to_reports_only_a_real_difference() {
        assert_eq!(
            renamed_to("acme/app", Some("acme/new-name")).as_deref(),
            Some("acme/new-name")
        );
        assert_eq!(renamed_to("acme/app", Some("ACME/App")), None);
        assert_eq!(renamed_to("acme/app", None), None);
        assert_eq!(renamed_to("acme/app", Some("  ")), None);
    }

    #[test]
    fn fetch_url_is_the_override_or_github() {
        let remotes = GitRemotes::default().with_url("Acme/App", "file:///tmp/remote.git");
        assert_eq!(remotes.fetch_url("acme/app"), "file:///tmp/remote.git");
        assert_eq!(
            GitRemotes::default().fetch_url("acme/app"),
            "https://github.com/acme/app.git"
        );
    }

    #[tokio::test]
    async fn clone_full_keeps_every_commit_and_every_branch() {
        let tmp = TempDir::new().unwrap();
        let (bare, url, _first) = bare_remote(tmp.path(), &[("a.txt", "1\n")]);
        for i in 2..=4 {
            push_commit(
                tmp.path(),
                "a.txt",
                &format!("{i}\n"),
                &format!("commit {i}"),
            );
        }
        git(
            &tmp.path().join("seed"),
            &["push", "-q", "origin", "main:side-branch"],
        );
        let dest = tmp.path().join("clone");

        clone_full_from(&url, "acme/app", &dest, "").await.unwrap();

        assert_eq!(
            git(&dest, &["rev-list", "--count", "--all"]),
            git(&bare, &["rev-list", "--count", "--all"])
        );
        assert_eq!(
            git(&dest, &["rev-parse", "--is-shallow-repository"]),
            "false"
        );
        assert!(git(&dest, &["branch", "-r"]).contains("origin/side-branch"));
        assert_eq!(
            git(&dest, &["config", "--get", "remote.origin.url"]),
            "https://github.com/acme/app.git"
        );
    }

    #[tokio::test]
    async fn refetch_scrubs_token_from_git_config() {
        let tmp = TempDir::new().unwrap();
        // A source URL that CONTAINS the secret, like an authed GitHub URL does: git records it
        // as origin on clone, and the scrub must replace it.
        let secret = "SECRETSECRET";
        let base = tmp.path().join(secret);
        std::fs::create_dir_all(&base).unwrap();
        let (_bare, url, _) = bare_remote(&base, &[("a.txt", "1\n")]);
        assert!(url.contains(secret));
        let dest = tmp.path().join("clone");

        clone_full_from(&url, "acme/app", &dest, secret)
            .await
            .unwrap();

        let config = std::fs::read_to_string(dest.join(".git/config")).unwrap();
        assert!(!config.contains(secret), "{config}");
        assert!(config.contains("https://github.com/acme/app.git"));
        // The reflog records where the clone came from: the secret must not survive there.
        let head_log = std::fs::read_to_string(dest.join(".git/logs/HEAD")).unwrap_or_default();
        assert!(!head_log.contains(secret), "{head_log}");
    }

    #[tokio::test]
    async fn clone_failures_are_classified_and_never_echo_the_secret() {
        let tmp = TempDir::new().unwrap();
        let missing = tmp.path().join("no-such-remote.git");
        let url = format!("file://{}", missing.display());
        let err = clone_full_from(&url, "acme/app", &tmp.path().join("clone"), "sekret")
            .await
            .unwrap_err();
        assert!(matches!(err, RefetchError::Network(_)), "{err:?}");
        assert!(!format!("{err:?}").contains("sekret"));
    }

    #[tokio::test]
    async fn the_probe_reads_a_real_remote_head() {
        let tmp = TempDir::new().unwrap();
        let (_bare, url, sha) = bare_remote(tmp.path(), &[("a.txt", "1\n")]);
        let head = probe_remote_from(&url, "acme/app", "").await.unwrap();
        assert_eq!(head.head_sha, sha);
        assert_eq!(head.default_branch.as_deref(), Some("main"));
        let broken = probe_remote_from("file:///definitely/not/here.git", "acme/app", "").await;
        assert!(
            matches!(broken, Err(RefetchError::Network(_))),
            "{broken:?}"
        );
    }
}
