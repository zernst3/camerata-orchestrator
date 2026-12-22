//! Bring an existing clone up to date from GitHub, with the token handled exactly as the clone
//! handles it (#1197). See `clone.rs` for the reasoning; in short, the token is given to git in
//! memory, as the answer to GitHub's request for credentials, and nowhere else:
//!
//! * the fetch runs in this process (gitoxide) against the tokenless address, so no program is
//!   started with the token on its command line or in its environment;
//! * the clone's `origin` and its `.git/config` are never written;
//! * every message is a plain sentence made here, from what kind of failure it was, so no word
//!   of a library's text (which can echo an address) reaches the operator; the text that is
//!   logged is passed through [`scrub`] first;
//! * after the fetch the clone's own files (not its objects) are searched for the token.
//!
//! This step only fetches the remote's branches into `refs/remotes/origin/*`. Moving the
//! checked-out branch forward is a local step the caller makes, and it never needs the token.
//! The fetch reports the branches the remote advertised this time, so the caller can tell a
//! branch with no namesake on origin from a leftover tracking ref (nothing prunes them).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::clone::{
    credentials_from, ensure_tls_provider, find_token_in_git_folder, token_may_travel, StopOnDrop,
};
use super::token_guard::{scrub, Token};
use crate::client_source::remote::{classify_git_failure, RefetchError, FULL_CLONE_REFSPEC};

/// The branches the remote advertised in one fetch, by their short names (`refs/heads/` removed).
/// A leftover `refs/remotes/origin/*` ref from an earlier fetch is not in here: nothing prunes
/// them, so a branch deleted on the remote would still have a local ref.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FetchedBranches {
    branches: Vec<String>,
}

impl FetchedBranches {
    /// Whether this fetch received a branch with this short name.
    pub(crate) fn has_branch(&self, branch: &str) -> bool {
        self.branches.iter().any(|name| name == branch)
    }

    /// How many branches there were, in words.
    pub(crate) fn count_label(&self) -> String {
        match self.branches.len() {
            1 => "1 branch".to_string(),
            n => format!("{n} branches"),
        }
    }

    fn from_ref_map(ref_map: &gix::protocol::fetch::RefMap) -> Self {
        use gix::protocol::handshake::Ref;
        let mut branches: Vec<String> = ref_map
            .remote_refs
            .iter()
            .filter_map(|remote| {
                let full_ref_name = match remote {
                    Ref::Peeled { full_ref_name, .. }
                    | Ref::Direct { full_ref_name, .. }
                    | Ref::Symbolic { full_ref_name, .. }
                    | Ref::Unborn { full_ref_name, .. } => full_ref_name,
                };
                full_ref_name
                    .strip_prefix(b"refs/heads/")
                    .map(|name| String::from_utf8_lossy(name).into_owned())
            })
            .collect();
        branches.sort();
        branches.dedup();
        Self { branches }
    }
}

/// Fetch every branch of `repo` from `remote_url` (an address without credentials) into the
/// clone at `dir`. `Err` is a plain sentence for the operator, and holds no token.
pub async fn fetch_all_branches(
    dir: &Path,
    repo: &str,
    remote_url: &str,
    token: Option<&Token>,
) -> Result<(), String> {
    fetch_all_branches_reporting(dir, repo, remote_url, token)
        .await
        .map(|_| ())
}

/// The same fetch as [`fetch_all_branches`], also reporting the branches the remote advertised
/// this time so the caller can tell whether the checked-out branch has a namesake on origin.
pub(crate) async fn fetch_all_branches_reporting(
    dir: &Path,
    repo: &str,
    remote_url: &str,
    token: Option<&Token>,
) -> Result<FetchedBranches, String> {
    let offered = if token_may_travel(remote_url) {
        token.cloned()
    } else {
        None
    };
    let stop = Arc::new(AtomicBool::new(false));
    let _guard = StopOnDrop(Arc::clone(&stop));
    let (dir_for_task, url) = (dir.to_path_buf(), remote_url.to_string());
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    let outcome = tokio::task::spawn_blocking(move || {
        ensure_tls_provider();
        tracing::dispatcher::with_default(&dispatch, || {
            fetch_blocking(&dir_for_task, &url, offered, &stop)
        })
    })
    .await;
    let text = match outcome {
        Ok(Ok(branches)) => return check_files(dir, repo, token).map(|()| branches),
        Ok(Err(text)) => text,
        Err(e) => format!("the fetch stopped: {e}"),
    };
    let text = scrub(&text, token);
    tracing::warn!(repo = %repo, detail = %text, "update from GitHub: the fetch failed");
    Err(match classify_git_failure(&text) {
        RefetchError::AuthFailed => format!(
            "GitHub did not accept the saved token for {repo} (or none is saved), so it was not \
             updated. Replace the token in Settings, then try again."
        ),
        RefetchError::RepoNotFound => format!(
            "GitHub has no repository {repo}, or the saved token cannot see it, so it was not \
             updated."
        ),
        RefetchError::Network(_) => format!(
            "{repo} was not updated: GitHub could not be reached, or the update could not be \
             saved here. The log has the reason."
        ),
    })
}

/// The files of the clone (not its objects) hold no token.
fn check_files(dir: &Path, repo: &str, token: Option<&Token>) -> Result<(), String> {
    let Some(token) = token else {
        return Ok(());
    };
    match find_token_in_git_folder(dir, token) {
        None => Ok(()),
        Some(found) => {
            tracing::error!(
                repo = %repo,
                file = %found.display(),
                "update from GitHub: the token reached the clone's own files"
            );
            Err(format!(
                "{repo} was not updated: the access token was found in the files of its clone, \
                 which it must never be. Check that clone before using it."
            ))
        }
    }
}

/// The fetch: every branch into `refs/remotes/origin/*`, the credentials answered from memory.
fn fetch_blocking(
    dir: &Path,
    url: &str,
    token: Option<Token>,
    stop: &AtomicBool,
) -> Result<FetchedBranches, String> {
    fetch_with(dir, url, token, stop, gix::open::Options::default())
}

/// [`fetch_blocking`] with the options the clone is opened with, so a test can open it with no
/// user or system git configuration at all (a machine where no git identity was ever set).
fn fetch_with(
    dir: &Path,
    url: &str,
    token: Option<Token>,
    stop: &AtomicBool,
    open: gix::open::Options,
) -> Result<FetchedBranches, String> {
    let dir: PathBuf = camerata_checks::repo_path::absolute_for_gix(dir)?;
    let chain = |e: &dyn std::fmt::Debug| format!("{e:?}");
    let mut local = gix::open_opts(&dir, open).map_err(|e| chain(&e))?;
    // Moving `refs/remotes/origin/*` writes a reflog entry, which needs a committer. A machine
    // that never set `user.name` and `user.email` has none, and the update would fail on every
    // run. A generic one is installed in memory on this handle only: it is not written to
    // `.git/config`.
    local
        .committer_or_set_generic_fallback()
        .map_err(|e| chain(&e))?;
    leave_out_own_network_settings(&mut local);
    let outcome = local
        .remote_at(url)
        .map_err(|e| chain(&e))?
        .with_refspecs([FULL_CLONE_REFSPEC], gix::remote::Direction::Fetch)
        .map_err(|e| chain(&e))?
        .connect(gix::remote::Direction::Fetch)
        .map_err(|e| chain(&e))?
        .with_credentials(credentials_from(token))
        .prepare_fetch(gix::progress::Discard, Default::default())
        .map_err(|e| chain(&e))?
        .receive(gix::progress::Discard, stop)
        .map_err(|e| chain(&e))?;
    Ok(FetchedBranches::from_ref_map(&outcome.ref_map))
}

/// Leave out what the clone's own configuration says about reaching a remote: another address for
/// a host (`url.<base>.insteadOf`), a proxy, a certificate rule or a credential program. A folder
/// the operator linked brings that configuration, so it must not decide where the token goes. The
/// operator's own settings stay, and the files are not changed.
pub(crate) fn leave_out_own_network_settings(repo: &mut gix::Repository) {
    use gix::config::Source;
    let mut config = repo.config_snapshot_mut();
    let own: Vec<_> = config
        .sections_and_ids()
        .filter(|(section, _)| {
            matches!(section.meta().source, Source::Local | Source::Worktree)
                && [&b"url"[..], b"http", b"credential", b"gitoxide"]
                    .iter()
                    .any(|name| section.header().name().eq_ignore_ascii_case(name))
        })
        .map(|(_, id)| id)
        .collect();
    for id in own {
        config.remove_section_by_id(id);
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
