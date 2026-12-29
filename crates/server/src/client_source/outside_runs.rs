//! The saved runs that sit outside every project (#906, #997).
//!
//! A run of `camerata inspect` over folders no app project holds, or a pass of `camerata
//! repeatability`, is saved like any run but no project lists it: the inspections list shows a
//! command line run only under a project that holds every repository the run inspected
//! ([`crate::routes::run_belongs_to_project`]), and a repeatability pass under none. Its Claude
//! Code session files (their prompts hold the client's source) were reachable only by
//! `camerata run delete-source --run <id>` for an id the operator had to know. This module lists
//! those runs, so the app (`GET /api/inspections/outside`) and the command line (`camerata run
//! outside`) can show them with their run-level "Delete source"
//! ([`super::run_sessions::delete_run_sessions`]) and "Import into a project"
//! ([`import_outside_run`], the command line's [`crate::run_import::import_cli_run`]).
//!
//! A run is listed when all of these hold:
//! - it records no project (a run that does belongs to that project);
//! - no project lists it (the same test the inspections list applies): a command line run
//!   (`camerata inspect` or `camerata repeatability`) over repositories no project holds in full,
//!   or an app run saved before runs recorded their project that no single project can place
//!   (#997 item 2: its repositories belong to more than one project, or to none), which carries the
//!   note [`UNPLACED_NOTE`] and offers Delete source only (placing it is #1014);
//! - it was never imported (an imported run's sessions are reached through its project).
//!
//! A saved run whose `run.json` is there and cannot be read but that keeps a session list (#997)
//! is listed too, by its folder's name, with the note [`RECORD_UNREADABLE_NOTE`] and Delete source
//! only: no project can place it, so this is the one place its sessions are found.
//!
//! It searches every state folder deletion searches ([`super::storage::StorageRoots::state_dirs`]),
//! the folder in use first, so every run it lists is one the run-level delete finds. A session
//! list that cannot be read is never read as empty: the row says so.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::purge::is_session_id;
use super::Refusal;
use crate::run_import::{ImportRefusal, Imported};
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

/// One saved run outside every project, as the app and the command line list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutsideRun {
    pub id: String,
    /// When it was started (RFC 3339).
    pub started: String,
    pub repos: Vec<String>,
    /// The backend it ran on, as recorded (`api` or `cli`).
    pub backend: String,
    /// The backend in plain words.
    pub backend_label: String,
    /// Where it was started: `cli` (`camerata inspect`), `repeatability` or `cockpit` (the app).
    /// `None` when the run's record could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<RunOrigin>,
    /// `None` when the run's record could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<InspectionStatus>,
    /// Why the run is listed here when it is not a command line run of no project, in one plain
    /// sentence: its record could not be read (#997).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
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

/// The note on a run whose `run.json` cannot be read (#997).
pub const RECORD_UNREADABLE_NOTE: &str = "The run record could not be read.";

/// The note on an app run no single project can place (#997 item 2).
pub const UNPLACED_NOTE: &str = "No single project holds this run's repositories.";

/// Whether `record` is a run that no project owns or lists: a command line run, or an app run
/// saved before runs recorded their project that no single project can place (#997 item 2: its
/// repositories now belong to more than one project, or to none that holds them all). An app run
/// that records its project is that project's, even when the project is gone.
fn is_outside(sets: &[crate::routes::ProjectRepoSet], record: &RunRecord) -> bool {
    record.project_id.is_none()
        && !sets
            .iter()
            .any(|set| crate::routes::run_belongs_to_project(sets, &set.id, record))
}

/// The note on a row of `record`, when there is more to say than its line: an app run no single
/// project can place.
fn note_of(record: &RunRecord) -> Option<String> {
    (record.origin == RunOrigin::Cockpit).then(|| UNPLACED_NOTE.to_string())
}

/// Every saved run outside every project, newest first. Runs that cannot be read
/// (another layout version) are left out, as the inspections list leaves them out. Blocking.
pub fn list_outside_runs(state: &AppState) -> Vec<OutsideRun> {
    let sets = crate::routes::project_repo_sets(state);
    // The Claude Code folder is read once for the whole list (AGENTS.md SPIRIT-OPTIMIZE-1).
    let present = state
        .storage_roots
        .claude_projects_dir
        .as_deref()
        .and_then(present_session_ids);
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out: Vec<OutsideRun> = Vec::new();
    for state_dir in state.storage_roots.state_dirs() {
        let Ok(entries) = std::fs::read_dir(state_dir.join("runs")) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        dirs.sort();
        for dir in dirs {
            let Ok(record) = crate::run_store::read_record_in(&dir) else {
                if let Some(row) = unreadable_run(state, present.as_ref(), &dir, &mut seen) {
                    out.push(row);
                }
                continue;
            };
            // The folder in use comes first: a run left in two folders is the first one's, as
            // the run-level delete finds it.
            if !seen.insert(record.run_id.clone()) {
                continue;
            }
            if !is_outside(&sets, &record) || state.inspections.find_run(&record.run_id).is_some() {
                continue;
            }
            let status = InspectionStatus::from(record.state(crate::run_store::liveness_of(&dir)));
            let session_files = session_files_of(present.as_ref(), &dir);
            let live = status == InspectionStatus::Live;
            out.push(OutsideRun {
                id: record.run_id.clone(),
                started: record.created_at.clone(),
                repos: record.repos.iter().map(|r| r.name.clone()).collect(),
                backend: record.models.backend.clone(),
                backend_label: backend_label(&record.models.backend),
                origin: Some(record.origin),
                status: Some(status),
                note: note_of(&record),
                session_files_line: session_files.line(),
                can_delete_source: !live && session_files != SessionFiles::None,
                can_import: !live && record.origin == RunOrigin::Cli,
                session_files,
            });
        }
    }
    out.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| b.id.cmp(&a.id)));
    out
}

/// The row of the run in `dir` whose `run.json` is there and cannot be read (#997), when it keeps
/// a session list: no project can place it, so this list is the one place its sessions are found
/// and its own Delete source removes them. It has no date, repositories or backend to show; its id
/// is its folder's name. `None` for a folder with no record (a delete's marked record is the
/// delete's to finish), with no list, already seen in an earlier state folder, or imported.
fn unreadable_run(
    state: &AppState,
    present: Option<&BTreeSet<String>>,
    dir: &Path,
    seen: &mut BTreeSet<String>,
) -> Option<OutsideRun> {
    if !dir.join("run.json").is_file() {
        return None;
    }
    if std::fs::symlink_metadata(crate::session_lists::run_list_path(dir)).is_err() {
        return None;
    }
    let id = dir.file_name()?.to_str()?.to_string();
    if !seen.insert(id.clone()) || state.inspections.find_run(&id).is_some() {
        return None;
    }
    let live = crate::run_store::liveness_of(dir) == crate::run_store::Liveness::Live;
    let session_files = session_files_of(present, dir);
    Some(OutsideRun {
        id,
        started: String::new(),
        repos: Vec::new(),
        backend: String::new(),
        backend_label: String::new(),
        origin: None,
        status: None,
        note: Some(RECORD_UNREADABLE_NOTE.to_string()),
        session_files_line: session_files.line(),
        can_delete_source: !live && session_files != SessionFiles::None,
        can_import: false,
        session_files,
    })
}

/// The list as the command line prints it: one block per run, then the two commands.
pub fn render_text(runs: &[OutsideRun]) -> String {
    if runs.is_empty() {
        return "No saved run sits outside every project.\n".to_string();
    }
    let mut out = String::new();
    for run in runs {
        match run.origin {
            Some(origin) => out.push_str(&format!(
                "{}  started {}  {}  {}  ({})\n  {}\n",
                run.id,
                run.started,
                run.repos.join(" + "),
                run.backend_label,
                origin.label(),
                run.session_files_line
            )),
            // A run whose record could not be read: its id, its sessions and the note.
            None => out.push_str(&format!("{}\n  {}\n", run.id, run.session_files_line)),
        }
        if let Some(note) = &run.note {
            out.push_str(&format!("  {note}\n"));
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
            why: format!(
                "the import task failed ({})",
                crate::crash_text::of_join(&e)
            ),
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
         to review it.{}",
        done.run_id,
        done.project_name,
        done.project_id,
        done.entry_id,
        done.findings,
        done.work.sentence()
    )
}

// ── The routes ───────────────────────────────────────────────────────────────────────────────

/// `GET /api/inspections/outside`: every saved run outside every project.
pub(crate) async fn list_route(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> axum::Json<serde_json::Value> {
    let runs = tokio::task::spawn_blocking(move || list_outside_runs(&state))
        .await
        .unwrap_or_default();
    axum::Json(serde_json::json!({ "runs": runs }))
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
             project with exactly these repositories, open it and press Import into a project \
             on this run's row on its Inspection screen.",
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
