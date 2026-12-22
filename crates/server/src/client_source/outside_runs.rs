//! The saved runs that sit outside every project (#906, #1557).
//!
//! A run no project owns is saved like any run but no project lists it. Its Claude Code session
//! files (their prompts hold the client's source) were reachable only by `camerata run
//! delete-source --run <id>` for an id the operator had to know. This module lists those runs, so
//! the app (`GET /api/inspections/outside`) and the command line (`camerata run outside`) can
//! show them with their run-level "Delete source" ([`super::run_sessions::delete_run_sessions`]),
//! "Delete runs" ([`delete_outside_runs`]) and "Import into a project" ([`import_outside_run`],
//! the command line's [`crate::run_import::import_cli_run`]).
//!
//! A run is listed when no project owns it by the one ownership rule
//! ([`crate::run_store::ownership::RunOwnership::owner_of`], the rule the inspections list
//! applies): it records no project and was never imported, or it records a project id but no
//! project of this data folder with that id holds every repository it inspected (a leftover test
//! run that recorded `proj-1` over `acme/app`) or it is a pass of `camerata repeatability`. An
//! imported run's sessions are reached through its project.
//!
//! It searches every state folder deletion searches ([`super::storage::StorageRoots::state_dirs`]),
//! the folder in use first, so every run it lists is one the run-level delete finds. A session
//! list that cannot be read is never read as empty: the row says so.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::purge::is_session_id;
use super::{PurgeOutcome, Refusal};
use crate::run_import::{ImportRefusal, Imported};
use crate::run_store::ownership::{Owner, RunOwnership};
use crate::run_store::{InspectionStatus, RunOrigin, RunRecord};
use crate::AppState;

/// Whether a run's Claude Code session files are still on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionFiles {
    /// The run keeps no list: it made no Claude Code call (the API backend), or its sessions
    /// were deleted.
    None,
    /// The run's list names `listed` sessions; `left` of them still have a file on this machine.
    /// `left` is `None` when there is no Claude Code folder to look in.
    Listed { listed: usize, left: Option<usize> },
    /// The list exists and cannot be read. Never read as empty.
    Unreadable { why: String },
}

/// Where a listed run stands: the saved run's own state, or `Unreadable` for a run folder whose
/// record (`run.json`) cannot be read but that keeps a list of Claude Code sessions (#997).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutsideStatus {
    Complete,
    Incomplete,
    Interrupted,
    Live,
    Unreadable,
}

impl From<InspectionStatus> for OutsideStatus {
    fn from(status: InspectionStatus) -> Self {
        match status {
            InspectionStatus::Complete => Self::Complete,
            InspectionStatus::Incomplete => Self::Incomplete,
            InspectionStatus::Interrupted => Self::Interrupted,
            InspectionStatus::Live => Self::Live,
        }
    }
}

/// The note on a run whose record cannot be read: what the row and the command line say.
pub const UNREADABLE_NOTE: &str = "run record could not be read";

/// One saved run outside every project, as the app and the command line list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutsideRun {
    pub id: String,
    /// When it was started (RFC 3339); empty when the record cannot be read.
    pub started: String,
    pub repos: Vec<String>,
    /// The backend it ran on, as recorded (`api` or `cli`); empty when the record cannot be read.
    pub backend: String,
    /// The backend in plain words.
    pub backend_label: String,
    /// Where it was started: `cli` (`camerata inspect`) or `repeatability`; absent when the
    /// record cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<RunOrigin>,
    pub status: OutsideStatus,
    pub session_files: SessionFiles,
    /// [`Self::session_files`] in the one sentence the app and the command line print.
    pub session_files_line: String,
    /// Whether "Delete source" is offered: it keeps a list of Claude Code sessions and no process
    /// is working on it.
    pub can_delete_source: bool,
    /// Whether "Import into a project" is offered: a `camerata inspect` run no process is working
    /// on (a repeatability pass saves no report, so there is nothing to import). The import
    /// itself still refuses, with the reason, a run that is not complete.
    pub can_import: bool,
    /// Whether "Delete runs" may take it (#1557): no process is working on it. The delete itself
    /// still refuses, with the reason, a run a project owns or one a process took since.
    #[serde(default)]
    pub can_delete_run: bool,
    /// Whether the run was started in a project that does not own it here: it records a project id
    /// this data folder does not have, or has over other repositories. Every data folder of the
    /// user shares one run store, so it may be a real run of a project in another one, and a
    /// delete says so. False for a repeatability pass, which is no project's own run anywhere.
    #[serde(default)]
    pub other_project: bool,
}

/// The backend a run recorded, in plain words.
pub fn backend_label(backend: &str) -> String {
    match backend {
        "cli" => "Claude Code subscription".to_string(),
        "api" => "API".to_string(),
        other => other.to_string(),
    }
}

fn sessions(n: usize) -> &'static str {
    if n == 1 {
        "session"
    } else {
        "sessions"
    }
}

impl SessionFiles {
    /// The one sentence that says whether session files remain.
    pub fn line(&self) -> String {
        match self {
            Self::None => "No Claude Code session files are listed for this run.".to_string(),
            Self::Listed {
                listed,
                left: Some(0),
            } => format!(
                "No Claude Code session file is left of the {listed} {} listed.",
                sessions(*listed)
            ),
            Self::Listed {
                listed,
                left: Some(left),
            } => format!(
                "Claude Code session files remain on this machine: {left} of the {listed} {} listed.",
                sessions(*listed)
            ),
            Self::Listed { listed, left: None } => format!(
                "{listed} Claude Code {} listed; there is no Claude Code folder on this machine \
                 to check them in.",
                sessions(*listed)
            ),
            Self::Unreadable { why } => format!(
                "The list of Claude Code sessions cannot be read ({why}), so it is not known \
                 which session files remain."
            ),
        }
    }
}

/// The ids of every Claude Code session that still has a file on this machine: for each real
/// project folder under `claude_dir`, its `<id>.jsonl` files and its `<id>` sidecar folders. The
/// same rules as the deletion's own search ([`super::purge::find_session_paths`]): a symlink in
/// `claude_dir` is not followed, and only a plain file or a real folder counts. Read once per
/// list, so the list costs one walk of the folder, not one per session. `None` when there is no
/// Claude Code folder to read. Blocking.
pub(super) fn present_session_ids(claude_dir: &Path) -> Option<BTreeSet<String>> {
    let read = std::fs::read_dir(claude_dir).ok()?;
    let mut out = BTreeSet::new();
    for project_dir in read.filter_map(Result::ok).map(|e| e.path()) {
        let Ok(meta) = std::fs::symlink_metadata(&project_dir) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&project_dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let id = if meta.is_file() {
                name.strip_suffix(".jsonl")
            } else if meta.is_dir() {
                Some(name)
            } else {
                None
            };
            if let Some(id) = id.filter(|id| is_session_id(id)) {
                out.insert(id.to_string());
            }
        }
    }
    Some(out)
}

/// What the run's list says about its session files, counted against `present` (the session ids
/// that have a file on this machine, [`present_session_ids`]). Blocking.
fn session_files_of(present: Option<&BTreeSet<String>>, run_dir: &Path) -> SessionFiles {
    let list = crate::session_lists::run_list_path(run_dir);
    if std::fs::symlink_metadata(&list).is_err() {
        return SessionFiles::None;
    }
    let entries = match crate::session_lists::read_list(&list) {
        Ok(entries) => entries,
        Err(why) => return SessionFiles::Unreadable { why },
    };
    let ids: BTreeSet<String> = entries
        .into_iter()
        .map(|s| s.session_id)
        .filter(|id| is_session_id(id))
        .collect();
    let left = present.map(|present| ids.iter().filter(|id| present.contains(*id)).count());
    SessionFiles::Listed {
        listed: ids.len(),
        left,
    }
}

/// Whether `record` is a run no project owns (#1557), by the one ownership rule
/// ([`RunOwnership::owner_of`]): the inspections list shows a project only the runs it owns, so
/// every other run is listed here and nowhere else.
fn is_outside(owners: &RunOwnership, record: &RunRecord) -> bool {
    owners.owner_of_record(record).is_none()
}

/// Whether the run folder `dir` keeps a list of Claude Code sessions (readable or not).
fn keeps_list(dir: &Path) -> bool {
    std::fs::symlink_metadata(crate::session_lists::run_list_path(dir)).is_ok()
}

/// The row of the run folder `dir` whose record cannot be read, when it keeps a list of Claude
/// Code sessions (#997): its id is the folder's name, it has no start, repositories, backend or
/// origin, and it offers "Delete source" and "Delete runs" (not while a process holds it) and no
/// import. `None` when it keeps no list (nothing to find or delete), when the folder's name is not
/// a run id, or when a project holds it as an imported run (that project's delete reaches its
/// sessions). Its session files are read only if its row is shown ([`with_session_files`]).
/// Blocking.
fn unreadable_row(owners: &RunOwnership, dir: &Path) -> Option<OutsideRun> {
    let id = dir.file_name()?.to_str()?.to_string();
    crate::run_import::run_dir_in(dir.parent()?, &id).ok()?;
    if !keeps_list(dir) || owners.imported(&id) {
        return None;
    }
    let live = crate::run_store::liveness_of(dir) == crate::run_store::Liveness::Live;
    Some(OutsideRun {
        id,
        started: String::new(),
        repos: Vec::new(),
        backend: String::new(),
        backend_label: String::new(),
        origin: None,
        status: OutsideStatus::Unreadable,
        session_files: SessionFiles::None,
        session_files_line: String::new(),
        can_delete_source: !live,
        can_import: false,
        can_delete_run: !live,
        other_project: false,
    })
}

/// Every run outside every project with its folder, newest first, then the runs whose record
/// cannot be read but that keep a list of sessions (#997). Each row's session files are not read
/// yet ([`with_session_files`] reads them for the rows shown): a store of thousands of runs costs
/// one record read each, not a session list each. Blocking.
fn outside_rows(state: &AppState) -> Vec<(OutsideRun, PathBuf)> {
    let owners = crate::routes::run_ownership(state);
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out: Vec<(OutsideRun, PathBuf)> = Vec::new();
    for state_dir in state.storage_roots.state_dirs() {
        let Ok(entries) = std::fs::read_dir(state_dir.join("runs")) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        dirs.sort();
        for dir in dirs {
            let Ok(record) = crate::run_store::read_record_in(&dir) else {
                // A record that cannot be read but a list of sessions that exists (#997): the
                // run is listed so its sessions can be found and deleted.
                if let Some(row) = unreadable_row(&owners, &dir) {
                    if seen.insert(row.id.clone()) {
                        out.push((row, dir));
                    }
                }
                continue;
            };
            // The folder in use comes first: a run left in two folders is the first one's, as
            // the run-level delete finds it.
            if !seen.insert(record.run_id.clone()) {
                continue;
            }
            if !is_outside(&owners, &record) {
                continue;
            }
            let status = InspectionStatus::from(record.state(crate::run_store::liveness_of(&dir)));
            let live = status == InspectionStatus::Live;
            let row = OutsideRun {
                id: record.run_id.clone(),
                started: record.created_at.clone(),
                repos: record.repos.iter().map(|r| r.name.clone()).collect(),
                backend: record.models.backend.clone(),
                backend_label: backend_label(&record.models.backend),
                origin: Some(record.origin),
                status: status.into(),
                session_files: SessionFiles::None,
                session_files_line: String::new(),
                can_delete_source: !live && keeps_list(&dir),
                can_import: !live && record.origin == RunOrigin::Cli,
                can_delete_run: !live,
                other_project: record.project_id.is_some()
                    && record.origin != RunOrigin::Repeatability,
            };
            out.push((row, dir));
        }
    }
    // Newest first; a run with no start (an unreadable record) after every dated run.
    out.sort_by(|(a, _), (b, _)| {
        let dated = |r: &OutsideRun| !r.started.is_empty();
        dated(b)
            .cmp(&dated(a))
            .then_with(|| b.started.cmp(&a.started))
            .then_with(|| b.id.cmp(&a.id))
    });
    out
}

/// `row` with what its list says about its session files, counted against `present` (the session
/// ids that have a file on this machine, [`present_session_ids`]). Blocking.
fn with_session_files(
    mut row: OutsideRun,
    dir: &Path,
    present: Option<&BTreeSet<String>>,
) -> OutsideRun {
    row.session_files = session_files_of(present, dir);
    row.session_files_line = row.session_files.line();
    row
}

/// The session ids that have a file on this machine, read once for a whole list (AGENTS.md
/// SPIRIT-OPTIMIZE-1). `None` when there is no Claude Code folder.
fn present_sessions(state: &AppState) -> Option<BTreeSet<String>> {
    state
        .storage_roots
        .claude_projects_dir
        .as_deref()
        .and_then(present_session_ids)
}

/// Every saved run outside every project, newest first, then the runs whose record cannot be read
/// but that keep a list of sessions (#997), each with its session files. The command line's list;
/// the app asks for one page at a time ([`outside_page`]). Blocking.
pub fn list_outside_runs(state: &AppState) -> Vec<OutsideRun> {
    let rows = outside_rows(state);
    let present = present_sessions(state);
    rows.into_iter()
        .map(|(row, dir)| with_session_files(row, &dir, present.as_ref()))
        .collect()
}

/// Which runs outside every project a view shows (#1135, #1557): one status (or every status), one
/// backend (or every backend) and a search on the repository names. The app's table and "Delete
/// all matching" send it; the server applies it, so the app never holds more than one page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutsideFilter {
    /// A status key (`complete`, `incomplete`, `interrupted`, `live`, `unreadable`) or `all`;
    /// absent is `all`.
    #[serde(default)]
    pub status: Option<String>,
    /// The backend in plain words, as a row's `backend_label` says it; absent is every backend.
    #[serde(default)]
    pub backend: Option<String>,
    /// Text a repository name must contain, ignoring case and the spaces around it.
    #[serde(default)]
    pub q: Option<String>,
}

impl OutsideStatus {
    /// The status as a query names it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Interrupted => "interrupted",
            Self::Live => "live",
            Self::Unreadable => "unreadable",
        }
    }
}

impl OutsideFilter {
    /// The one status the filter keeps, `None` for every status. A status it does not know is
    /// refused with the reason, never read as every status: "Delete all matching" must never
    /// widen to every run because of a misspelt word.
    pub fn status(&self) -> Result<Option<OutsideStatus>, String> {
        let Some(key) = self.status.as_deref().map(str::trim) else {
            return Ok(None);
        };
        if key.is_empty() || key == "all" {
            return Ok(None);
        }
        [
            OutsideStatus::Complete,
            OutsideStatus::Incomplete,
            OutsideStatus::Interrupted,
            OutsideStatus::Live,
            OutsideStatus::Unreadable,
        ]
        .into_iter()
        .find(|s| s.key() == key)
        .map(Some)
        .ok_or_else(|| {
            format!(
                "The status {key:?} is not one of complete, incomplete, interrupted, live, \
                 unreadable or all."
            )
        })
    }

    /// The rows of `rows` the filter keeps, in their order. Refused as [`Self::status`] is.
    pub fn apply<'a, T>(
        &self,
        rows: &'a [(OutsideRun, T)],
    ) -> Result<Vec<&'a (OutsideRun, T)>, String> {
        let status = self.status()?;
        let backend = self
            .backend
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty());
        let needle = self
            .q
            .as_deref()
            .map(|q| q.trim().to_lowercase())
            .unwrap_or_default();
        Ok(rows
            .iter()
            .filter(|(run, _)| status.is_none_or(|s| run.status == s))
            .filter(|(run, _)| backend.is_none_or(|b| run.backend_label == b))
            .filter(|(run, _)| {
                needle.is_empty()
                    || run
                        .repos
                        .iter()
                        .any(|repo| repo.to_lowercase().contains(&needle))
            })
            .collect())
    }
}

/// One page of the runs outside every project, as `GET /api/inspections/outside` answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct OutsidePage {
    /// The page: the matches from `offset`, at most `limit` of them, newest first, each with its
    /// session files.
    pub runs: Vec<OutsideRun>,
    /// Every run outside every project.
    pub total: usize,
    /// The runs the filter matches.
    pub matched: usize,
    /// How many of the matches were started in a project that does not own them here
    /// ([`OutsideRun::other_project`]): what "Delete all matching" names before it deletes.
    #[serde(default)]
    pub matched_other_project: usize,
    /// Where the page starts among the matches.
    pub offset: usize,
    /// Every backend among all the runs, in plain words, for the backend filter.
    pub backends: Vec<String>,
}

/// The page of the runs outside every project that `filter` matches, from `offset`, at most
/// `limit` (every match when `None`). Only the page's rows have their session files read.
/// Blocking.
pub fn outside_page(
    state: &AppState,
    filter: &OutsideFilter,
    offset: usize,
    limit: Option<usize>,
) -> Result<OutsidePage, String> {
    let rows = outside_rows(state);
    let matched = filter.apply(&rows)?;
    let backends: BTreeSet<&str> = rows
        .iter()
        .map(|(run, _)| run.backend_label.as_str())
        .filter(|label| !label.is_empty())
        .collect();
    let page: Vec<&(OutsideRun, PathBuf)> = matched
        .iter()
        .skip(offset)
        .take(limit.unwrap_or(usize::MAX))
        .copied()
        .collect();
    let present = if page.is_empty() {
        None
    } else {
        present_sessions(state)
    };
    Ok(OutsidePage {
        runs: page
            .into_iter()
            .map(|(row, dir)| with_session_files(row.clone(), dir, present.as_ref()))
            .collect(),
        total: rows.len(),
        matched: matched.len(),
        matched_other_project: matched.iter().filter(|(run, _)| run.other_project).count(),
        offset,
        backends: backends.into_iter().map(str::to_string).collect(),
    })
}

// ── Deleting runs outside every project (#1557) ──────────────────────────────────────────────

/// Delete the saved run `run_id`, which must be outside every project: its Claude Code session
/// files (the ones its list names), then its folder, under its lock, the way a project delete
/// removes a saved run ([`super::purge::remove_saved_run`]). Refused, with the reason and nothing
/// removed, for a run a project owns ([`RunOwnership::owner_of`]: a project started it, or a
/// project imported it), a run a
/// process works on, and a run whose session files could not all be removed.
pub async fn delete_outside_run(
    state: &AppState,
    owners: &RunOwnership,
    run_id: &str,
) -> Result<(), String> {
    let dir = super::run_sessions::find_run_dir(state, run_id)
        .map_err(|refusal| refusal.message)?
        .ok_or_else(|| format!("No saved run {run_id} was found."))?;
    match crate::run_store::read_record_in(&dir) {
        Ok(record) => {
            if let Some(Owner::Started(_)) = owners.owner_of_record(&record) {
                return Err(format!(
                    "Run {run_id} belongs to a project. Delete it from the project instead."
                ));
            }
        }
        // Listed as unreadable (#997) only when it keeps a list of sessions.
        Err(_) if keeps_list(&dir) => {}
        Err(e) => {
            return Err(format!(
                "Run {run_id} could not be read ({e}), so it was kept."
            ))
        }
    }
    if owners.imported(run_id) {
        return Err(format!(
            "Run {run_id} was imported into a project. Delete it from that project instead."
        ));
    }
    let mut held = super::purge::HeldRuns::take([dir.clone()]).map_err(|live| {
        format!(
            "Run {run_id} is being worked on right now ({}). Wait for it to finish or stop it, \
             then delete it again.",
            live.join(", ")
        )
    })?;
    let claude = state.storage_roots.claude_projects_dir.clone();
    let ids = if keeps_list(&dir) {
        let (claude_dir, run_dir) = (claude.clone(), dir.clone());
        tokio::task::spawn_blocking(move || {
            super::run_sessions::remove_listed_session_ids(claude_dir.as_deref(), &run_dir)
        })
        .await
        .unwrap_or_else(|e| Err(format!("the removal task failed ({e})")))
        .map(|(_, ids)| ids)
        .map_err(|why| {
            format!(
                "Run {run_id} was kept: its Claude Code session files could not be removed \
                 ({why})."
            )
        })?
    } else {
        Vec::new()
    };
    match super::purge::remove_saved_run(&mut held, claude, dir, ids, None).await {
        PurgeOutcome::Removed | PurgeOutcome::AlreadyAbsent => Ok(()),
        PurgeOutcome::Failed { error } => Err(format!("Run {run_id} was kept: {error}")),
        other => Err(format!("Run {run_id} was kept: {other:?}")),
    }
}

/// What a delete of runs outside every project did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RunsDeleted {
    /// How many runs were deleted.
    pub deleted: usize,
    /// The runs that were kept, each with the reason.
    pub refused: Vec<RunRefused>,
}

/// One run a delete kept, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRefused {
    pub run_id: String,
    pub message: String,
}

/// Delete each of `run_ids` that is outside every project ([`delete_outside_run`]), one at a time
/// (one run's lock held at a time, whatever the count). Duplicates are deleted once.
pub async fn delete_outside_runs(state: &AppState, run_ids: &[String]) -> RunsDeleted {
    // Every project's repositories and the imports, read once for the whole delete. If they
    // cannot be read, nothing is deleted: an empty answer would read as "no project owns
    // anything".
    let reader = state.clone();
    let owners =
        match tokio::task::spawn_blocking(move || crate::routes::run_ownership(&reader)).await {
            Ok(owners) => owners,
            Err(e) => {
                return RunsDeleted {
                    deleted: 0,
                    refused: run_ids
                        .iter()
                        .map(|run_id| RunRefused {
                            run_id: run_id.clone(),
                            message: format!(
                            "Run {run_id} was kept: which project owns it could not be read ({e})."
                        ),
                        })
                        .collect(),
                }
            }
        };
    let mut done = RunsDeleted::default();
    let mut seen = BTreeSet::new();
    for run_id in run_ids {
        if !seen.insert(run_id.as_str()) {
            continue;
        }
        match delete_outside_run(state, &owners, run_id).await {
            Ok(()) => done.deleted += 1,
            Err(message) => done.refused.push(RunRefused {
                run_id: run_id.clone(),
                message,
            }),
        }
    }
    done
}

/// The list as the command line prints it: one block per run, then the two commands.
pub fn render_text(runs: &[OutsideRun]) -> String {
    if runs.is_empty() {
        return "No saved run sits outside every project.\n".to_string();
    }
    let mut out = String::new();
    for run in runs {
        if run.status == OutsideStatus::Unreadable {
            out.push_str(&format!(
                "{}  {UNREADABLE_NOTE}\n  {}\n",
                run.id, run.session_files_line
            ));
            continue;
        }
        let origin = run.origin.map_or("unknown origin", RunOrigin::label);
        out.push_str(&format!(
            "{}  started {}  {}  {}  ({origin})\n  {}\n",
            run.id,
            run.started,
            run.repos.join(" + "),
            run.backend_label,
            run.session_files_line
        ));
        if run.other_project {
            out.push_str(
                "  Started in a project that does not own it here. It may belong to a project in \
                 another Camerata data folder.\n",
            );
        }
    }
    out.push_str(
        "\nRemove a run's Claude Code session files with `camerata run delete-source --run <id>`.\n\
         Import a run into a project with `camerata run import --run <id> --project <project id>`.\n",
    );
    out
}

/// The list as the command line reads it: this user's state folders and Claude Code folder, and
/// the app's store in its data folder (`CAMERATA_DATA_DIR`) for the projects and the imports.
pub async fn list_outside_runs_here() -> Result<Vec<OutsideRun>, Refusal> {
    let data_dir = crate::app_dirs::camerata_dir().ok_or_else(|| {
        Refusal::conflict(
            "no_data_dir",
            "The app's data folder could not be found, so it cannot be told which runs sit \
             outside every project.",
        )
    })?;
    let state = AppState::from_data_dir(&data_dir)
        .with_storage_roots(super::storage::StorageRoots::from_environment());
    Ok(
        tokio::task::spawn_blocking(move || list_outside_runs(&state))
            .await
            .unwrap_or_default(),
    )
}

/// The folder of the saved run `run_id`: the first state folder that has it, else where the
/// folder in use would hold it (the import then says no such run exists).
fn run_dir_of(state: &AppState, run_id: &str) -> Result<PathBuf, ImportRefusal> {
    let dirs = state.storage_roots.state_dirs();
    for dir in &dirs {
        let candidate = crate::run_import::run_dir_in(&dir.join("runs"), run_id)?;
        if candidate.join("run.json").is_file() {
            return Ok(candidate);
        }
    }
    let root = dirs
        .first()
        .map(|d| d.join("runs"))
        .unwrap_or_else(crate::run_store::runs_dir);
    crate::run_import::run_dir_in(&root, run_id)
}

/// "Import into a project" from the app: the command line's import
/// ([`crate::run_import::import_cli_run`]) of the saved run `run_id` into the app's own store, so
/// the app need not be closed. `project_id` `None` imports into the one project whose
/// repositories are the run's. Every refusal is the command line's, with its reason.
pub async fn import_outside_run(
    state: &AppState,
    run_id: &str,
    project_id: Option<&str>,
) -> Result<Imported, ImportRefusal> {
    let run_dir = run_dir_of(state, run_id)?;
    let corpus_path = camerata_rules::corpus_path();
    let rules = if corpus_path.exists() {
        Some(camerata_rules::load_corpus_lenient(&corpus_path).await.0)
    } else {
        None
    };
    let state = state.clone();
    let project_id = project_id.map(str::to_string);
    tokio::task::spawn_blocking(move || {
        crate::run_import::import_cli_run(
            &state,
            &crate::run_import::ImportRequest {
                run_dir: &run_dir,
                project_id: project_id.as_deref(),
                rules: rules.as_ref(),
            },
        )
    })
    .await
    .unwrap_or_else(|e| {
        Err(ImportRefusal::StoreWriteFailed {
            run_id: run_id.to_string(),
            why: format!("the import task failed ({e})"),
        })
    })
}

/// What an import from the app did, in the words the app shows. The command line's message tells
/// the operator to reopen the app; an import made by the app is in its store already.
pub fn imported_in_app_message(done: &Imported) -> String {
    if done.already_imported {
        return done.message();
    }
    format!(
        "Imported run {} into project {} ({}) as inspection {} with {} findings. Open the project \
         to review it.",
        done.run_id, done.project_name, done.project_id, done.entry_id, done.findings
    )
}

// ── The routes ───────────────────────────────────────────────────────────────────────────────

/// The query of `GET /api/inspections/outside` (#1557): the filter ([`OutsideFilter`]) and the
/// page. A field it does not know is refused, so a misspelt filter never shows every run.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OutsideQuery {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    backend: Option<String>,
    #[serde(default)]
    q: Option<String>,
    /// Where the page starts among the matches; 0 when absent.
    #[serde(default)]
    offset: Option<usize>,
    /// The most rows on the page; every match when absent (at most [`OUTSIDE_PAGE_MAX`]).
    #[serde(default)]
    limit: Option<usize>,
}

/// The most rows one page of `GET /api/inspections/outside` holds when the caller asks for more.
pub(crate) const OUTSIDE_PAGE_MAX: usize = 500;

fn bad_request(message: String) -> axum::response::Response {
    use axum::response::IntoResponse;
    (
        axum::http::StatusCode::BAD_REQUEST,
        axum::Json(serde_json::json!({ "ok": false, "code": "bad_request", "message": message })),
    )
        .into_response()
}

/// `GET /api/inspections/outside`: one page of the saved runs outside every project that the
/// filter matches (`status`, `backend`, `q`), from `offset`, at most `limit`, newest first, with
/// `total` (every run outside every project), `matched` and the backends there are (#1557). With
/// no `limit` every match is listed, up to [`OUTSIDE_PAGE_MAX`].
pub(crate) async fn list_route(
    axum::extract::State(state): axum::extract::State<AppState>,
    query: Result<axum::extract::Query<OutsideQuery>, axum::extract::rejection::QueryRejection>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let axum::extract::Query(query) = match query {
        Ok(query) => query,
        Err(e) => return bad_request(format!("The list query could not be read ({e}).")),
    };
    let filter = OutsideFilter {
        status: query.status,
        backend: query.backend,
        q: query.q,
    };
    let offset = query.offset.unwrap_or(0);
    let limit = Some(
        query
            .limit
            .unwrap_or(OUTSIDE_PAGE_MAX)
            .min(OUTSIDE_PAGE_MAX),
    );
    let page = tokio::task::spawn_blocking(move || outside_page(&state, &filter, offset, limit))
        .await
        .unwrap_or_else(|e| Err(format!("the list task failed ({e})")));
    match page {
        Ok(page) => axum::Json(page).into_response(),
        Err(message) => bad_request(message),
    }
}

/// The body of `POST /api/inspections/outside/delete` (#1557): either the runs the owner selected
/// (`run_ids`), or every run a filter matches (`matching`) with the count he was shown and
/// confirmed (`expected`). A field it does not know is refused.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteRunsBody {
    #[serde(default)]
    run_ids: Option<Vec<String>>,
    #[serde(default)]
    matching: Option<OutsideFilter>,
    #[serde(default)]
    expected: Option<usize>,
}

/// `POST /api/inspections/outside/delete`: delete saved runs outside every project, never
/// automatically and never by a guessed pattern (#1557). The app sends it only after the owner
/// confirmed what it names.
///
/// - `{"run_ids": [...]}` deletes those runs.
/// - `{"matching": {"status": ..., "backend": ..., "q": ...}, "expected": N}` deletes every run the
///   filter matches now, only when that is still `N` runs; otherwise nothing is deleted and the
///   answer (409, `list_changed`) says how many match now.
///
/// Each run is deleted as [`delete_outside_run`] does; a run a project owns, a live one and one
/// whose session files could not be removed are kept and named in `refused` with the reason. The
/// answer is `{"ok": true, "deleted": n, "refused": [{"run_id", "message"}]}`.
pub(crate) async fn delete_route(
    axum::extract::State(state): axum::extract::State<AppState>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    let body: DeleteRunsBody = match serde_json::from_slice(&body) {
        Ok(body) => body,
        Err(e) => {
            return bad_request(format!(
                "The delete request could not be read ({e}). Send {{\"run_ids\": [...]}} or \
                 {{\"matching\": {{...}}, \"expected\": <count>}}."
            ))
        }
    };
    let run_ids: Vec<String> = match (body.run_ids, body.matching, body.expected) {
        (Some(ids), None, None) => ids,
        (None, Some(filter), Some(expected)) => {
            let reader = state.clone();
            let matched = tokio::task::spawn_blocking(move || {
                let rows = outside_rows(&reader);
                filter.apply(&rows).map(|rows| {
                    rows.into_iter()
                        .map(|(run, _)| run.id.clone())
                        .collect::<Vec<_>>()
                })
            })
            .await
            .unwrap_or_else(|e| Err(format!("the list task failed ({e})")));
            let ids = match matched {
                Ok(ids) => ids,
                Err(message) => return bad_request(message),
            };
            if ids.len() != expected {
                return (
                    StatusCode::CONFLICT,
                    axum::Json(serde_json::json!({
                        "ok": false,
                        "code": "list_changed",
                        "matched": ids.len(),
                        "message": format!(
                            "The list changed since you looked: {} runs match now, not \
                             {expected}. Nothing was deleted. Look at the list again and confirm \
                             the new count.",
                            ids.len()
                        ),
                    })),
                )
                    .into_response();
            }
            ids
        }
        (None, Some(_), None) => {
            return bad_request(
                "A delete of every matching run needs \"expected\": the count you confirmed."
                    .to_string(),
            )
        }
        _ => {
            return bad_request(
                "Send either \"run_ids\", or \"matching\" with \"expected\", not both.".to_string(),
            )
        }
    };
    let done = delete_outside_runs(&state, &run_ids).await;
    axum::Json(serde_json::json!({
        "ok": true,
        "deleted": done.deleted,
        "refused": done.refused,
    }))
    .into_response()
}

/// The body of `POST /api/inspections/:id/import`. A field it does not know is refused, so a
/// misspelt `project_id` never imports into a project the caller did not name.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImportBody {
    /// The project to import into; the one whose repositories are the run's when absent.
    #[serde(default)]
    pub(crate) project_id: Option<String>,
}

/// The project `body` names: `Ok(None)` for an empty body or one that names none. A body that is
/// not an [`ImportBody`] is refused with the plain reason: a request that may name a project is
/// never read as one that names none.
fn named_project(body: &[u8]) -> Result<Option<String>, String> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let parsed: ImportBody = serde_json::from_slice(body).map_err(|e| {
        format!(
            "The import request could not be read ({e}). Send no body, or {{\"project_id\": \"<project id>\"}}."
        )
    })?;
    Ok(parsed.project_id.filter(|p| !p.trim().is_empty()))
}

/// A refusal in the words the app shows. The command line's words name `--project` and the
/// command line; in the app the way on is a project and its Inspection screen.
pub fn refusal_in_app_message(refusal: &ImportRefusal) -> String {
    match refusal {
        ImportRefusal::NoProject { run_id, repos } => format!(
            "No project in the app holds exactly the repositories of run {run_id} ({}). Create a \
             project with exactly these repositories, then press Import into a project on this \
             run's row again.",
            crate::run_import::plain_list(repos)
        ),
        ImportRefusal::ProjectAmbiguous {
            run_id,
            repos,
            projects,
        } => format!(
            "More than one project in the app holds the repositories of run {run_id} ({}): {}. \
             Choose one of them in the list and press Import again.",
            crate::run_import::plain_list(repos),
            crate::run_import::plain_list(projects)
        ),
        // The command line's other words name a project with `--project`; in the app the
        // project is chosen in the list.
        other => other.to_string().replace(" with --project", ""),
    }
}

/// `POST /api/inspections/:id/import`: "Import into a project". The body is empty or
/// `{"project_id": "<id>"}`; anything else is refused with 400 and nothing is written. The words
/// in `message` are the ones the app shows, on success and on a refusal.
pub(crate) async fn import_route(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::extract::Path(run_id): axum::extract::Path<String>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    let project_id = match named_project(&body) {
        Ok(project_id) => project_id,
        Err(message) => {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({
                    "ok": false,
                    "code": "bad_request",
                    "message": message,
                })),
            )
                .into_response();
        }
    };
    match import_outside_run(&state, &run_id, project_id.as_deref()).await {
        Ok(done) => axum::Json(serde_json::json!({
            "ok": true,
            "code": if done.already_imported { "already_imported" } else { "imported" },
            "message": imported_in_app_message(&done),
            "run_id": done.run_id,
            "project_id": done.project_id,
            "entry_id": done.entry_id,
        }))
        .into_response(),
        Err(refusal) => {
            let status = match &refusal {
                ImportRefusal::InvalidRunId(_) => StatusCode::BAD_REQUEST,
                ImportRefusal::RunNotFound { .. } | ImportRefusal::ProjectUnknown { .. } => {
                    StatusCode::NOT_FOUND
                }
                _ => StatusCode::CONFLICT,
            };
            (
                status,
                axum::Json(serde_json::json!({
                    "ok": false,
                    "code": refusal.code(),
                    "message": refusal_in_app_message(&refusal),
                })),
            )
                .into_response()
        }
    }
}
