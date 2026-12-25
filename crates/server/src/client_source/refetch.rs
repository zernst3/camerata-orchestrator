//! Re-fetching a repo's source after it was deleted: a FULL-history clone of the latest code (or
//! of the commit the inspection read), then the usual "N commits newer than the inspection"
//! status. Remediation and the monthly delta retest need the latest code; reproducing or
//! disputing a finding needs the inspected commit; both come from here.
//!
//! Full history is deliberate (never `--depth`): the inspected commit must always be reachable,
//! or finding code views and the delta rescan would silently lose their anchor.

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use super::git;
use super::records::{now_rfc3339, RefetchRecord};
use super::remote::{
    clone_full_from, fetch_commit_from, probe_remote_from, renamed_to, RefetchError,
};
use super::status::{project_and_repo, resolve_dir, source_status, RepoSourceStatus};
use super::Refusal;
use crate::workspace;
use crate::AppState;

/// Which code to bring back.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RefetchTarget {
    /// The default branch's head.
    Latest,
    /// Exactly this commit (40 hex characters), checked out detached.
    Commit { sha: String },
}

/// Body of `POST .../source/refetch`.
#[derive(Debug, Clone, Deserialize)]
pub struct RefetchRequest {
    pub target: RefetchTarget,
}

/// What a successful re-fetch produced.
#[derive(Debug)]
pub struct RefetchOutcome {
    pub status: RepoSourceStatus,
    /// GitHub now calls the repository this; the project still records the old name.
    pub renamed_to: Option<String>,
    /// The inspected commit was asked for but the remote does not serve it; the latest source
    /// was fetched instead. Carries the commit that was asked for.
    pub commit_not_on_remote: Option<String>,
}

/// The operator-facing refusal for a failed network git step.
pub fn refusal_for(error: RefetchError, repo: &str) -> Refusal {
    match error {
        RefetchError::AuthFailed => Refusal::conflict(
            "auth_failed",
            format!(
                "GitHub refused Camerata's token for {repo}. The token may be revoked or lack \
                 access to this repository."
            ),
        ),
        RefetchError::RepoNotFound => Refusal::conflict(
            "repo_not_found",
            format!(
                "GitHub has no repository at {repo}. It was deleted, renamed, or made private to \
                 this token."
            ),
        ),
        RefetchError::Network(message) => Refusal {
            status: axum::http::StatusCode::BAD_GATEWAY,
            code: "network",
            message,
            rule_file: None,
            running_job: None,
        },
    }
}

fn no_token() -> Refusal {
    Refusal::conflict(
        "no_token",
        "No GitHub token is set. Add one under Credentials.",
    )
}

/// What the re-fetch dialog shows before the operator chooses.
#[derive(Debug, serde::Serialize)]
pub struct RemoteInfo {
    pub default_branch: Option<String>,
    pub head_sha: String,
    /// Filled in after a clone; the dialog shows the short sha until then.
    pub head_date: Option<String>,
}

/// A repo outside GitHub (a `non_github/...` name) has no GitHub remote to probe or clone from.
/// Refused before any URL is built, so nothing is aimed at a name that is not a real coordinate.
pub(crate) fn require_github_for_network(repo: &str) -> Result<(), Refusal> {
    workspace::require_github_repo(repo)
        .map_err(|e| Refusal::conflict("not_on_github", e.to_string()))
}

/// Ask the remote for its default branch and head (`git ls-remote --symref`, no API call).
pub async fn probe_remote(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
) -> Result<RemoteInfo, Refusal> {
    let (_, repo) = project_and_repo(state, project_id, repo_param)?;
    let token = state.github_token().ok_or_else(no_token)?;
    require_github_for_network(&repo)?;
    let url = state.git_remotes.fetch_url(&repo);
    let head = probe_remote_from(&url, &repo, &token)
        .await
        .map_err(|e| refusal_for(e, &repo))?;
    Ok(RemoteInfo {
        default_branch: head.default_branch,
        head_sha: head.head_sha,
        head_date: None,
    })
}

/// A destination that may be cloned into: absent, or an existing EMPTY directory.
fn destination_is_free(dir: &std::path::Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Re-fetch the source of `repo`, requiring the configured disk headroom
/// (`CAMERATA_MIN_DISK_HEADROOM_GB`, default 10 GiB). See the module docs and the design,
/// section 7.
pub async fn refetch_source(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
    request: &RefetchRequest,
) -> Result<RefetchOutcome, Refusal> {
    refetch_source_with_headroom(
        state,
        project_id,
        repo_param,
        request,
        workspace::disk_headroom_threshold_bytes(),
    )
    .await
}

/// [`refetch_source`] with the headroom requirement passed in, so a test can demand an
/// impossible amount without touching the process environment.
pub async fn refetch_source_with_headroom(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
    request: &RefetchRequest,
    min_headroom_bytes: u64,
) -> Result<RefetchOutcome, Refusal> {
    let (_, repo) = project_and_repo(state, project_id, repo_param)?;
    if let RefetchTarget::Commit { sha } = &request.target {
        if !git::is_full_sha(sha) {
            return Err(Refusal::bad_request(
                "invalid_sha",
                "sha must be a full 40-character commit id.",
            ));
        }
    }

    // 1. Preconditions.
    match source_status(state, project_id, &repo).await {
        RepoSourceStatus::Present { path, .. } => {
            return Err(Refusal::conflict(
                "already_present",
                format!(
                    "{repo} is already on disk at {path}; use Clone / update or the git panel."
                ),
            ));
        }
        RepoSourceStatus::Deleted { .. }
        | RepoSourceStatus::Unresolved { .. }
        | RepoSourceStatus::Mismatch { .. } => {}
    }
    let token = state.github_token().ok_or_else(no_token)?;
    if state.jobs.has_running_for_project(project_id) || state.source_ops.scan_running(project_id) {
        return Err(Refusal::conflict(
            "scan_in_progress",
            "A scan is running for this project. Wait for it to finish or cancel it first.",
        ));
    }
    let Some(_claim) = state.source_ops.try_begin(project_id, &repo) else {
        return Err(Refusal::conflict(
            "scan_in_progress",
            format!("Another operation on {repo} is already running. Wait for it to finish."),
        ));
    };

    // 2. Destination: the recorded override, else the workspace layout.
    let Some(dest) = resolve_dir(state, &repo) else {
        return Err(Refusal::conflict(
            "no_path",
            "Pick a workspace folder first, then re-fetch.",
        ));
    };
    if !destination_is_free(&dest) {
        return Err(Refusal::conflict(
            "destination_not_empty",
            format!(
                "{} already contains files; move them aside or link that folder instead.",
                dest.display()
            ),
        ));
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| {
            Refusal::conflict(
                "destination_not_empty",
                format!("Could not create {}: {e}.", parent.display()),
            )
        })?;

        // 3. Headroom, measured where the clone lands.
        if let Err(e) = workspace::ensure_disk_headroom(parent, min_headroom_bytes) {
            return Err(Refusal::conflict("no_disk_headroom", e.to_string()));
        }
    }

    // 4. Clone, full history.
    require_github_for_network(&repo)?;
    let url = state.git_remotes.fetch_url(&repo);
    clone_full_from(&url, &repo, &dest, &token)
        .await
        .map_err(|e| refusal_for(e, &repo))?;

    // 5. Check out the requested target.
    let mut commit_not_on_remote = None;
    let target_label = match &request.target {
        RefetchTarget::Latest => "latest".to_string(),
        RefetchTarget::Commit { sha } => {
            let have = git::commit_exists(&dest, sha).await
                || fetch_commit_from(&dest, &url, sha, &repo, &token).await;
            if have {
                checkout_detached(&dest, sha).await.map_err(|why| {
                    Refusal::conflict("network", format!("checkout failed: {why}"))
                })?;
                format!("commit:{sha}")
            } else {
                // The clone stays at the latest source; say plainly that the commit is gone.
                commit_not_on_remote = Some(sha.clone());
                "latest".to_string()
            }
        }
    };

    // 6. Rename detection: GitHub redirects clones silently.
    let renamed = renamed_to(
        &repo,
        state
            .git_remotes
            .current_full_name(&repo, &token)
            .await
            .as_deref(),
    );

    // 7. Record and report.
    let record = RefetchRecord {
        seq: 0,
        repo: repo.clone(),
        path: dest.to_string_lossy().into_owned(),
        sha: git::head_sha(&dest).await,
        target: target_label,
        completed_at: now_rfc3339(),
    };
    if let Err(e) = state.source_records.add_refetch(project_id, record) {
        tracing::warn!(error = %e, "could not persist the re-fetch record");
    }
    Ok(RefetchOutcome {
        status: source_status(state, project_id, &repo).await,
        renamed_to: renamed,
        commit_not_on_remote,
    })
}

/// Check out the commit `sha` detached in the clone `dest` this re-fetch just made (what `git
/// checkout --detach` did), in process through gitoxide, so no system git is needed (#587).
async fn checkout_detached(dest: &std::path::Path, sha: &str) -> Result<(), String> {
    let (dest, sha) = (dest.to_path_buf(), sha.to_string());
    tokio::task::spawn_blocking(move || checkout_detached_blocking(&dest, &sha))
        .await
        .map_err(|e| format!("the checkout stopped: {}", crate::crash_text::of_join(&e)))?
}

/// The checkout itself. It is for a fresh clone only, and guards what it cannot see:
///
/// - a working tree with any change to a tracked file is refused, so nothing the operator wrote
///   is overwritten (the clone was made into an empty folder a moment ago, so there is none);
/// - only the files the current checkout tracks are removed, and a folder only once it is empty,
///   so an untracked file survives and keeps its folder;
/// - the commit's files never land on a file or folder the clone does not track: that is
///   refused before anything is removed;
/// - an index path that is not a plain relative path is refused before anything is removed.
pub(super) fn checkout_detached_blocking(dest: &std::path::Path, sha: &str) -> Result<(), String> {
    use gix::refs::transaction::{Change, LogChange, PreviousValue, RefEdit, RefLog};

    let dest = camerata_checks::repo_path::absolute_for_gix(dest)?;
    let repo = gix::open(&dest).map_err(|e| format!("couldn't open the clone: {e}"))?;
    let wanted = gix::ObjectId::from_hex(sha.as_bytes()).map_err(|e| e.to_string())?;
    let commit = git::commit_of(&repo, wanted)
        .ok_or_else(|| format!("{sha} is not a commit in the clone"))?;
    let tree = repo
        .find_commit(commit)
        .and_then(|c| c.tree_id())
        .map_err(|e| format!("couldn't read the commit {sha}: {e}"))?
        .detach();
    if repo
        .is_dirty()
        .map_err(|e| format!("couldn't read the clone's status: {e}"))?
    {
        return Err("the clone has changes, so the commit was not checked out over them".into());
    }
    let workdir = repo
        .workdir()
        .ok_or("the clone has no working tree")?
        .to_path_buf();

    // What the current checkout tracks, and what the commit will.
    let current = repo
        .open_index()
        .map_err(|e| format!("couldn't read the clone's index: {e}"))?;
    let tracked = plain_index_paths(&current, "the clone's index")?;
    let mut index = repo
        .index_from_tree(&tree)
        .map_err(|e| format!("couldn't read the commit's tree: {e}"))?;
    let incoming = plain_index_paths(&index, "the commit")?;

    // Nothing is touched when one of the commit's files would land on something that is not
    // tracked now (gitoxide writes over an existing file whenever the folder is not empty).
    let tracked_now: std::collections::HashSet<&std::path::Path> =
        tracked.iter().map(std::path::PathBuf::as_path).collect();
    for path in &incoming {
        if let Some(clash) = untracked_in_the_way(&workdir, path, &tracked_now) {
            return Err(format!(
                "{} is not tracked and the commit has a file there; nothing was changed",
                clash.display()
            ));
        }
    }

    // Take the current checkout's files away.
    let mut folders = std::collections::BTreeSet::new();
    for path in &tracked {
        let full = workdir.join(path);
        match std::fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_dir() => folders.insert(path.clone()),
            Ok(_) => {
                std::fs::remove_file(&full)
                    .map_err(|e| format!("couldn't remove {}: {e}", path.display()))?;
                false
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(format!("couldn't read {}: {e}", path.display())),
        };
        folders.extend(
            path.ancestors()
                .skip(1)
                .filter(|p| !p.as_os_str().is_empty())
                .map(std::path::Path::to_path_buf),
        );
    }
    // Deepest first (a folder sorts before everything under it); one that is not empty stays.
    for folder in folders.iter().rev() {
        let _ = std::fs::remove_dir(workdir.join(folder));
    }

    // Write the commit's files and its index.
    let mut options = repo
        .checkout_options(gix::worktree::stack::state::attributes::Source::IdMapping)
        .map_err(|e| format!("couldn't read the checkout settings: {e}"))?;
    options.destination_is_initially_empty = false;
    options.overwrite_existing = false;
    let objects = repo
        .objects
        .clone()
        .into_arc()
        .map_err(|e| format!("couldn't read the clone's objects: {e}"))?;
    let outcome = gix::worktree::state::checkout(
        &mut index,
        &workdir,
        objects,
        &gix::progress::Discard,
        &gix::progress::Discard,
        &std::sync::atomic::AtomicBool::new(false),
        options,
    )
    .map_err(|e| format!("couldn't write the commit's files: {e}"))?;
    if !outcome.collisions.is_empty() || !outcome.errors.is_empty() {
        return Err(format!(
            "{} of the commit's files could not be written",
            outcome.collisions.len() + outcome.errors.len()
        ));
    }
    index
        .write(Default::default(), Default::default())
        .map_err(|e| format!("couldn't write the clone's index: {e}"))?;

    // HEAD, detached at the commit. The reflog line needs a committer; a machine with no git
    // has no git identity, so Camerata names itself when the configuration names nobody.
    let fallback = gix::actor::Signature {
        name: "Camerata".into(),
        email: "camerata@localhost".into(),
        time: gix::date::Time::now_local_or_utc(),
    };
    let mut time = gix::date::parse::TimeBuf::default();
    let committer = match repo.committer() {
        Some(Ok(configured)) => configured,
        _ => fallback.to_ref(&mut time),
    };
    let edit = RefEdit {
        change: Change::Update {
            log: LogChange {
                mode: RefLog::AndReference,
                force_create_reflog: false,
                message: format!("checkout: moving to {commit}").into(),
            },
            expected: PreviousValue::Any,
            new: gix::refs::Target::Object(commit),
        },
        name: "HEAD"
            .try_into()
            .map_err(|e| format!("couldn't name HEAD: {e}"))?,
        deref: false,
    };
    repo.edit_references_as([edit], Some(committer))
        .map_err(|e| format!("couldn't move HEAD to {sha}: {e:?}"))?;
    Ok(())
}

/// Every path `index` lists, each refused unless it is a plain relative path (no root, no `..`).
fn plain_index_paths(
    index: &gix::index::File,
    what: &str,
) -> Result<Vec<std::path::PathBuf>, String> {
    use std::path::Component;
    let mut paths = Vec::new();
    for entry in index.entries() {
        let path = gix::path::from_bstr(entry.path(index))
            .map_err(|e| format!("{what} lists a path this system cannot use: {e}"))?
            .into_owned();
        if path.as_os_str().is_empty()
            || !path.components().all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(format!(
                "{what} lists a path that is not plain: {}",
                path.display()
            ));
        }
        paths.push(path);
    }
    Ok(paths)
}

/// What on disk is in the way of writing `path` under `workdir`, when it is not tracked now:
/// `path` itself (a file or a folder), or a folder above it that is a file.
fn untracked_in_the_way(
    workdir: &std::path::Path,
    path: &std::path::Path,
    tracked_now: &std::collections::HashSet<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    let mut so_far = std::path::PathBuf::new();
    let parts: Vec<_> = path.components().collect();
    for (i, part) in parts.iter().enumerate() {
        so_far.push(part);
        let Ok(meta) = std::fs::symlink_metadata(workdir.join(&so_far)) else {
            return None;
        };
        let last = i + 1 == parts.len();
        if (last || !meta.is_dir()) && !tracked_now.contains(so_far.as_path()) {
            return Some(so_far);
        }
        if !meta.is_dir() {
            // A tracked file where the commit has a folder: it is removed first.
            return None;
        }
    }
    None
}

/// `POST /api/projects/:id/repos/:repo/source/remote`: the dialog's probe. A POST because it
/// contacts the repository's host with the operator's token, which reading a page never does.
pub async fn remote_probe(
    State(state): State<AppState>,
    Path((id, repo)): Path<(String, String)>,
) -> Response {
    match probe_remote(&state, &id, &repo).await {
        Ok(info) => Json(serde_json::json!({
            "ok": true,
            "default_branch": info.default_branch,
            "head_sha": info.head_sha,
            "head_date": info.head_date,
        }))
        .into_response(),
        Err(refusal) => refusal.into_response(),
    }
}

/// `POST /api/projects/:id/repos/:repo/source/refetch`.
pub async fn refetch(
    State(state): State<AppState>,
    Path((id, repo)): Path<(String, String)>,
    Json(request): Json<RefetchRequest>,
) -> Response {
    match refetch_source(&state, &id, &repo, &request).await {
        Err(refusal) => refusal.into_response(),
        Ok(outcome) => match outcome.commit_not_on_remote {
            // The latest clone IS in place; the dialog refreshes the card and shows why the
            // requested commit could not be used.
            Some(sha) => Json(serde_json::json!({
                "ok": false,
                "code": "commit_not_on_remote",
                "message": format!(
                    "The inspected commit {sha} is not reachable from any branch or tag on GitHub \
                     (history was rewritten). The latest source was fetched instead; finding code \
                     views for this inspection are unavailable."
                ),
                "status": outcome.status,
                "renamed_to": outcome.renamed_to,
            }))
            .into_response(),
            None => Json(serde_json::json!({
                "ok": true,
                "status": outcome.status,
                "renamed_to": outcome.renamed_to,
            }))
            .into_response(),
        },
    }
}
