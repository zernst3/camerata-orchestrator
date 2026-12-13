//! Per-repo SOURCE STATUS: is the client's code on this machine, was it deleted, or was it
//! never here? A derived view over the disk and the two stores; nothing about it is stored.
//!
//! The four states drive the Workspace repo card, the scan surface's rescan gating, the finding
//! modal's banner and the readiness gate (design, section 2.4).

use std::path::PathBuf;

use serde::Serialize;

use super::git;
use super::records::{format_bytes, group_thousands, DeletionRecord, RefetchRecord};
use super::Refusal;
use crate::workspace;
use crate::AppState;

/// The state of one repo's source on this machine.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RepoSourceStatus {
    /// A clone whose `origin` matches the repo is on disk.
    Present {
        repo: String,
        path: String,
        head_sha: Option<String>,
        head_branch: Option<String>,
        dirty: bool,
        /// The commit the latest inspection that covered this repo read.
        inspected_sha: Option<String>,
        inspected_at: Option<String>,
        /// `git rev-list --count <inspected>..HEAD`; `None` with no inspection or when the
        /// inspected commit is not in this clone.
        newer_commits: Option<u64>,
        /// `git cat-file -e <inspected>^{commit}` succeeded.
        inspected_commit_reachable: bool,
        /// A deletion record exists for this repo (it was deleted and fetched back).
        has_deletion_history: bool,
    },
    /// The source was deleted by Camerata and has not been fetched back since.
    Deleted {
        repo: String,
        path: String,
        deleted_at: String,
        record_id: String,
        inspected_sha: Option<String>,
        total_files: u64,
        total_bytes: u64,
        /// What was removed, in the card's words: "2,729 files, 182.9 MB removed". Composed
        /// here so the one formatter ([`super::records::format_bytes`]) serves the record, the
        /// card and the API.
        summary: String,
        /// The deletion left a Claude Code session file, session list or saved run behind, so
        /// deleting again finishes it (#889). The card offers "Finish deleting".
        sessions_left: bool,
    },
    /// Nothing on disk and no record: the pre-existing "not cloned / not linked" state (also what
    /// a freshly imported project's repos are).
    Unresolved {
        repo: String,
        path: Option<String>,
        reason: String,
    },
    /// A folder is there but is not this repository (wrong origin, no origin). Reported, never
    /// touched.
    Mismatch {
        repo: String,
        path: String,
        reason: String,
    },
}

impl RepoSourceStatus {
    /// The repo this status is about.
    pub fn repo(&self) -> &str {
        match self {
            RepoSourceStatus::Present { repo, .. }
            | RepoSourceStatus::Deleted { repo, .. }
            | RepoSourceStatus::Unresolved { repo, .. }
            | RepoSourceStatus::Mismatch { repo, .. } => repo,
        }
    }

    /// `Some((deleted_at, record_id))` for a `Deleted` repo.
    pub fn deleted(&self) -> Option<(&str, &str)> {
        match self {
            RepoSourceStatus::Deleted {
                deleted_at,
                record_id,
                ..
            } => Some((deleted_at, record_id)),
            _ => None,
        }
    }
}

/// The project and the repo AS THE PROJECT SPELLS IT, for an endpoint addressed by
/// `(project id, repo name)`. Refuses with `unknown_project` (404) or `repo_not_in_project` (409).
/// The first check of every source operation (R1 of the deletion guard).
pub(crate) fn project_and_repo(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
) -> Result<(crate::project::Project, String), Refusal> {
    let project = state.projects.get(project_id).ok_or_else(|| {
        Refusal::not_found(
            "unknown_project",
            format!("project not found: {project_id}"),
        )
    })?;
    // The project's own repos, else a repo one of its saved inspections audited: a project still
    // in onboarding owns its repos through its inspections (the same ownership reading uses,
    // `read::project_owns_repo`), so it can delete the source of what it inspected.
    let repo = project
        .repos
        .iter()
        .find(|r| r.eq_ignore_ascii_case(repo_param.trim()))
        .cloned()
        .or_else(|| {
            super::read::is_owner_name(repo_param.trim())
                .then(|| state.inspections.audited_spelling(&project.id, repo_param))
                .flatten()
        })
        .ok_or_else(|| {
            Refusal::conflict(
                "repo_not_in_project",
                format!("{repo_param} is not one of this project's repositories."),
            )
        })?;
    Ok((project, repo))
}

/// Where the repo's folder is, per the machine-local override else the workspace layout. The ONE
/// way to find a repo's folder for deletion, reading and re-fetch.
pub(crate) fn resolve_dir(state: &AppState, repo: &str) -> Option<PathBuf> {
    workspace::resolve_repo_dir(
        state.settings.repo_path(repo).as_deref(),
        state.settings.workspace_root().as_deref(),
        repo,
    )
}

/// The newest inspection entry of the project that covers `repo` with a commit, if any.
pub(crate) fn inspected_entry(
    state: &AppState,
    project_id: &str,
    repo: &str,
) -> Option<crate::inspections::InspectionEntry> {
    state.inspections.newest_with_sha(project_id, repo)
}

/// The deletion record that still stands, i.e. the newest deletion unless a re-fetch is newer.
/// A deletion followed by a re-fetch is history; a re-fetch followed by a deletion is deleted.
fn newer_deletion(
    deletion: Option<DeletionRecord>,
    refetch: Option<&RefetchRecord>,
) -> Option<DeletionRecord> {
    let deletion = deletion?;
    let fetched_back_later = refetch.is_some_and(|r| r.seq > deletion.seq);
    (!fetched_back_later).then_some(deletion)
}

/// The deletion record behind a `Deleted` repo, without any git probing: `Some` exactly when
/// [`source_status`] would answer `Deleted`. Cheap enough to run on every scan request, which is
/// where "source deleted" must be answered before anything tries to read the missing folder.
pub(crate) fn deleted_record(
    state: &AppState,
    project_id: &str,
    repo: &str,
) -> Option<DeletionRecord> {
    if resolve_dir(state, repo)
        .as_deref()
        .is_some_and(workspace::is_git_repo)
    {
        return None;
    }
    newer_deletion(
        state.source_records.latest_deletion(project_id, repo),
        state
            .source_records
            .latest_refetch(project_id, repo)
            .as_ref(),
    )
}

/// The status of one repo of `project_id`. Never errors: every failure is a state.
pub async fn source_status(state: &AppState, project_id: &str, repo: &str) -> RepoSourceStatus {
    let dir = resolve_dir(state, repo);
    let mut deletion = state.source_records.latest_deletion(project_id, repo);
    let refetch = state.source_records.latest_refetch(project_id, repo);

    // A folder that is a git checkout decides the matter by what it IS, whatever the records say:
    // an operator who cloned the repo back by hand has source on disk.
    if let Some(dir) = dir.as_deref().filter(|d| workspace::is_git_repo(d)) {
        let path = dir.to_string_lossy().into_owned();
        return match workspace::detect_origin(dir).await {
            Ok(found) if found.eq_ignore_ascii_case(repo.trim()) => {
                present(state, project_id, repo, dir, path, deletion.is_some()).await
            }
            Ok(found) => RepoSourceStatus::Mismatch {
                repo: repo.to_string(),
                path,
                reason: format!("that folder is a different repo (origin: {found})"),
            },
            Err(e) => RepoSourceStatus::Mismatch {
                repo: repo.to_string(),
                path,
                // The same words the readiness gate has always shown for this failure.
                reason: e.to_string(),
            },
        };
    }

    // No checkout on disk. A project with no record of its own (it only inspected the repo) hears
    // the record of another project that owns it, as reading does.
    if deletion.is_none() && refetch.is_none() {
        deletion = super::read::other_projects_using(state, project_id, repo)
            .iter()
            .find_map(|p| deleted_record(state, &p.id, repo));
    }
    // The newest of {deletion, re-fetch} decides.
    if let Some(deletion) = newer_deletion(deletion, refetch.as_ref()) {
        return RepoSourceStatus::Deleted {
            repo: repo.to_string(),
            path: deletion.path.clone(),
            deleted_at: deletion.completed_at.clone(),
            record_id: deletion.id.clone(),
            inspected_sha: deletion.inspected_sha.clone(),
            total_files: deletion.total_files,
            total_bytes: deletion.total_bytes,
            summary: format!(
                "{} files, {} removed",
                group_thousands(deletion.total_files),
                format_bytes(deletion.total_bytes)
            ),
            sessions_left: super::delete::left_session_items(&deletion),
        };
    }

    let (path, reason) = match &dir {
        None => (
            None,
            "no local path set — choose the repo's folder (or set a workspace root)".to_string(),
        ),
        Some(d) if d.is_dir() => (
            Some(d.to_string_lossy().into_owned()),
            "that folder is not a git clone (no .git)".to_string(),
        ),
        Some(d) => (
            Some(d.to_string_lossy().into_owned()),
            "not cloned yet".to_string(),
        ),
    };
    RepoSourceStatus::Unresolved {
        repo: repo.to_string(),
        path,
        reason,
    }
}

async fn present(
    state: &AppState,
    project_id: &str,
    repo: &str,
    dir: &std::path::Path,
    path: String,
    has_deletion_history: bool,
) -> RepoSourceStatus {
    let head_sha = git::head_sha(dir).await;
    let head_branch = git::head_branch(dir).await;
    let dirty = git::dirty_file_count(dir).await > 0;
    let entry = inspected_entry(state, project_id, repo);
    let inspected_sha = entry
        .as_ref()
        .and_then(|e| e.sha_for(repo))
        .map(str::to_string);
    let inspected_at = entry.as_ref().map(|e| e.finished_at.clone());
    let (inspected_commit_reachable, newer_commits) = match inspected_sha.as_deref() {
        Some(sha) if git::commit_exists(dir, sha).await => {
            (true, git::commits_between(dir, sha, "HEAD").await)
        }
        _ => (false, None),
    };
    RepoSourceStatus::Present {
        repo: repo.to_string(),
        path,
        head_sha,
        head_branch,
        dirty,
        inspected_sha,
        inspected_at,
        newer_commits,
        inspected_commit_reachable,
        has_deletion_history,
    }
}
