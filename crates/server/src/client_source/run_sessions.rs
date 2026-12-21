//! The Claude Code sessions of one saved run, removed by the run's own list (#889).
//!
//! Every `claude -p` call persists its prompt, client source included, in a session file of
//! Claude Code's. A run keeps the list of its sessions in its folder ([`crate::session_lists`]).
//! Three things remove sessions through that list, and this module is the one place that does it
//! so they cannot disagree:
//!
//! - [`remove_listed_session_ids`]: remove the files a run's list names, and say whether any is
//!   left. The saved-run cleanup ([`crate::run_store::prune_runs`]) calls it before it deletes a
//!   run folder (under the list's lock, #940), so the ids are never lost with the folder.
//! - [`delete_run_sessions`]: "Delete source" for ONE run that no project owns (a command line
//!   run nobody imported): the sessions go, then the list. The run's findings and any checkout
//!   stay. It never touches another run's or project's sessions.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::purge::{
    find_session_paths, is_session_id, remove_after_sessions, remove_path, sessions_still_named,
    walk_totals,
};
use super::{PurgeOutcome, Refusal};
use crate::AppState;

/// What removing the sessions on a run's list did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRemoval {
    /// Sessions the list names (each id once).
    pub sessions: usize,
    /// Session files and sidecar folders removed.
    pub files_removed: u64,
    /// Bytes those held.
    pub bytes_removed: u64,
    /// Sessions the list names that had no file left (already removed).
    pub already_gone: usize,
}

/// Remove every Claude Code session file the list in `run_dir` names, under `claude_dir`. `Ok`
/// only when none of them is left, with the ids the list named when it was read: whoever then
/// removes the list (or the run folder) re-reads it under its lock against these
/// ([`remove_after_sessions`], #940), so an id listed since is never lost with it. `Err` says why
/// one could not be removed, or why the list could not be read (never read as empty). A list that
/// does not exist names nothing. Blocking.
pub(crate) fn remove_listed_session_ids(
    claude_dir: Option<&Path>,
    run_dir: &Path,
) -> Result<(SessionRemoval, Vec<String>), String> {
    let list = crate::session_lists::run_list_path(run_dir);
    let mut ids: Vec<String> = crate::session_lists::read_list(&list)?
        .into_iter()
        .map(|s| s.session_id)
        .filter(|id| is_session_id(id))
        .collect();
    ids.sort();
    ids.dedup();
    let mut out = SessionRemoval {
        sessions: ids.len(),
        ..SessionRemoval::default()
    };
    if ids.is_empty() {
        return Ok((out, ids));
    }
    let Some(claude_dir) = claude_dir else {
        return Err(
            "it names Claude Code sessions and there is no Claude Code session folder to remove \
             them from"
                .to_string(),
        );
    };
    let mut failed: Vec<String> = Vec::new();
    for id in &ids {
        let found = find_session_paths(claude_dir, id);
        if found.is_empty() {
            out.already_gone += 1;
            continue;
        }
        for (path, _) in found {
            let (files, bytes) = walk_totals(&path, &[]);
            match remove_path(&path) {
                PurgeOutcome::Removed => {
                    out.files_removed += files;
                    out.bytes_removed += bytes;
                }
                PurgeOutcome::AlreadyAbsent => {}
                other => failed.push(format!("{}: {other:?}", path.display())),
            }
        }
    }
    if !failed.is_empty() {
        return Err(format!(
            "{} Claude Code session file(s) could not be removed ({})",
            failed.len(),
            failed.join("; ")
        ));
    }
    match sessions_still_named(Some(claude_dir), &ids, None) {
        Some(why) => Err(why),
        None => Ok((out, ids)),
    }
}

/// Whether the run folder `dir` keeps a list of Claude Code sessions (a link or a file: whatever
/// is there is read, and refused with its reason when it cannot be).
fn keeps_session_list(dir: &std::path::Path) -> bool {
    std::fs::symlink_metadata(crate::session_lists::run_list_path(dir)).is_ok()
}

/// The folder of the saved run `run_id` in the first state folder that has it: one with a record,
/// or one whose record is gone or unreadable but that keeps a list of sessions (#997), so the
/// sessions of a run the app cannot read can still be deleted.
pub(super) fn find_run_dir(state: &AppState, run_id: &str) -> Result<Option<PathBuf>, Refusal> {
    let invalid = |_| {
        Refusal::bad_request(
            "invalid_run_id",
            format!("{run_id:?} is not a run id: it must be one folder name."),
        )
    };
    for dir in state.storage_roots.state_dirs() {
        let candidate =
            crate::run_import::run_dir_in(&dir.join("runs"), run_id).map_err(invalid)?;
        if candidate.join("run.json").is_file() || keeps_session_list(&candidate) {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// What "Delete source" on a saved run did, for the app and the command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSourceDeleted {
    pub run_id: String,
    #[serde(flatten)]
    pub removed: SessionRemoval,
}

impl RunSourceDeleted {
    /// The one plain sentence the result line and the command line print.
    pub fn message(&self) -> String {
        let run = &self.run_id;
        let n = self.removed.sessions;
        if n == 0 {
            return format!(
                "Run {run} had no Claude Code session files on this machine. Nothing was removed."
            );
        }
        // Keyed on the files actually removed: sessions that were listed but had no file left
        // are said to be that, not "removed".
        if self.removed.files_removed == 0 {
            return if n == 1 {
                format!(
                    "The Claude Code session listed for run {run} had no file left on this machine. Nothing was removed."
                )
            } else {
                format!(
                    "The {n} Claude Code sessions listed for run {run} had no files left on this machine. Nothing was removed."
                )
            };
        }
        format!(
            "The Claude Code session files of run {run} were removed from this machine. Its \
             findings, reports and any checkout stay."
        )
    }
}

/// "Delete source" for one saved run no project owns ([`crate::run_store::ownership`]): remove the
/// Claude Code sessions its list names (the prompts hold the client's source), then the list.
/// Refuses a run that does not exist, one a project started or imported (that project's own
/// "Delete source" reaches its sessions) and one a process is working on. When a session file
/// cannot be removed the list stays, so a second attempt finds the rest.
pub async fn delete_run_sessions(
    state: &AppState,
    run_id: &str,
) -> Result<RunSourceDeleted, Refusal> {
    let dir = find_run_dir(state, run_id)?.ok_or_else(|| {
        Refusal::not_found("unknown_run", format!("No saved run {run_id} was found."))
    })?;
    // A record that cannot be read does not stop the delete when the run keeps a list of sessions
    // (#997): the list is what names the files, and the row says the record is unreadable. With
    // no list there is nothing to delete and no way to tell the run is the caller's to touch.
    let record = match crate::run_store::read_record_in(&dir) {
        Ok(record) => Some(record),
        Err(_) if keeps_session_list(&dir) => None,
        Err(e) => {
            return Err(Refusal::conflict(
                "run_unreadable",
                format!("Run {run_id} could not be read ({e}), so its sessions were not touched."),
            ))
        }
    };
    // Whose run it is, by the one ownership rule (`run_store::ownership`): a run that records a
    // project id over a repository that project does not hold is no project's, and its sessions
    // are deleted here.
    let owners = {
        let reader = state.clone();
        tokio::task::spawn_blocking(move || crate::routes::run_ownership(&reader))
            .await
            .map_err(|e| {
                Refusal::conflict(
                    "run_owner_unknown",
                    format!(
                        "Which project owns run {run_id} could not be read ({e}), so its \
                         sessions were not touched."
                    ),
                )
            })?
    };
    if record.as_ref().is_some_and(|r| {
        matches!(
            owners.owner_of_record(r),
            Some(crate::run_store::ownership::Owner::Started(_))
        )
    }) {
        return Err(Refusal::conflict(
            "run_belongs_to_a_project",
            format!(
                "Run {run_id} belongs to a project. Delete the source from the project instead."
            ),
        ));
    }
    if owners.imported(run_id) {
        return Err(Refusal::conflict(
            "run_imported",
            format!(
                "Run {run_id} was imported into a project. Delete the source from that project \
                 instead."
            ),
        ));
    }
    // A process working on the run (or a resume) holds its lock; nothing is deleted under it.
    let lock = crate::run_store::RunLock::acquire(&dir).map_err(|e| {
        Refusal::conflict(
            "scan_in_progress",
            format!("Run {run_id} cannot be changed now: {e}."),
        )
    })?;
    let claude = state.storage_roots.claude_projects_dir.clone();
    let run_dir = dir.clone();
    let result = tokio::task::spawn_blocking(move || {
        let (removal, ids) = remove_listed_session_ids(claude.as_deref(), &run_dir)?;
        // Every session it named is clear: the list goes, under its lock and only if no session
        // was listed since it was read (a recheck of the run writes to it without the run's lock).
        let list = crate::session_lists::run_list_path(&run_dir);
        match remove_after_sessions(claude.as_deref(), &list, &ids, None) {
            PurgeOutcome::Removed | PurgeOutcome::AlreadyAbsent => Ok(removal),
            PurgeOutcome::Failed { error } => Err(error),
            other => Err(format!("{}: {other:?}", list.display())),
        }
    })
    .await
    .unwrap_or_else(|e| Err(format!("the removal task failed ({e})")));
    drop(lock);
    match result {
        Ok(removed) => Ok(RunSourceDeleted {
            run_id: run_id.to_string(),
            removed,
        }),
        Err(why) => Err(Refusal::conflict(
            "sessions_not_removed",
            format!(
                "The Claude Code sessions of run {run_id} were not all removed: {why}. The run's \
                 list is kept, so delete again to retry."
            ),
        )),
    }
}

/// "Delete source" for the saved run `run_id` as the command line runs it: this user's runs and
/// Claude Code folders, the app's store in its data folder (`CAMERATA_DATA_DIR`) to see whether
/// the run was imported. Close the app first: it reads its store when it opens.
pub async fn delete_run_sessions_here(run_id: &str) -> Result<RunSourceDeleted, Refusal> {
    let data_dir = crate::app_dirs::camerata_dir().ok_or_else(|| {
        Refusal::conflict(
            "no_data_dir",
            "The app's data folder could not be found, so it cannot be checked whether this run \
             was imported into a project. Nothing was removed.",
        )
    })?;
    let state = AppState::from_data_dir(&data_dir)
        .with_storage_roots(super::storage::StorageRoots::from_environment());
    delete_run_sessions(&state, run_id).await
}
