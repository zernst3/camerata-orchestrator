//! The list of Claude Code sessions a run creates, kept on disk (#889).
//!
//! Every `claude -p` call persists its prompt, client source included, in a session file of
//! Claude Code's. "Delete source" removes exactly the sessions Camerata recorded. A saved
//! inspection records them only when a run finishes, so a run that fails, is killed, crashes or
//! is never imported would leave session files nobody could find. The list closes that: each
//! session is appended to a file BEFORE its call is made ([`camerata_llm::session_sink`]), and
//! deletion reads the file as well as the saved inspection.
//!
//! Where a list lives:
//! - A saved run keeps `model-sessions.jsonl` in its own folder (`runs/<id>/`), through every
//!   attempt: a resume appends to the same file, so the earlier attempt's ids stay. A run with
//!   no project has the same file. Importing the run into a project copies its ids onto the
//!   inspection ([`merge_run_sessions`]).
//! - A call with no run folder (the synchronous audit route, an alternatives rescan) keeps one
//!   list per project in `<state folder>/model-sessions/<project id>.jsonl`, or in `no-project.jsonl`
//!   when there is no project.
//!
//! A list that cannot be written refuses the call; a list that cannot be read refuses the
//! deletion step that needed it (never read as empty).

use std::path::{Path, PathBuf};

use camerata_llm::session_sink::{read_session_list, ModelSession, SessionSink, SESSION_LIST_FILE};

/// The folder, inside a state folder, that holds the lists of calls with no run folder.
pub const LOOSE_DIR: &str = "model-sessions";

/// The file name used for calls that belong to no project.
pub const NO_PROJECT_FILE: &str = "no-project.jsonl";

/// The list inside the run folder `run_dir`.
pub fn run_list_path(run_dir: &Path) -> PathBuf {
    run_dir.join(SESSION_LIST_FILE)
}

/// The sink of a run: its list is the run folder's. A run that has no folder to keep a list in
/// gets a sink that refuses every CLI call (nothing is sent without a list to record it in).
pub fn sink_for_run(store: Option<&crate::run_store::RunStore>) -> SessionSink {
    match store {
        Some(store) => SessionSink::journaled(run_list_path(store.dir())),
        None => SessionSink::refusing(
            "this run could not be saved, so there is no place to keep the list of its Claude \
             Code sessions",
        ),
    }
}

/// A file name for a project id that is safe on any filesystem and never collides with another
/// id's (every byte outside `[A-Za-z0-9-]` is written as `_xx`).
fn file_name_for(project_id: Option<&str>) -> String {
    let Some(id) = project_id.filter(|id| !id.is_empty()) else {
        return NO_PROJECT_FILE.to_string();
    };
    let mut name = String::with_capacity(id.len() + 6);
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' {
            name.push(b as char);
        } else {
            name.push_str(&format!("_{b:02x}"));
        }
    }
    name.push_str(".jsonl");
    name
}

/// The list of a call with no run folder, in the state folder `state_dir`.
pub fn loose_list_in(state_dir: &Path, project_id: Option<&str>) -> PathBuf {
    state_dir.join(LOOSE_DIR).join(file_name_for(project_id))
}

/// The sink of a call with no run folder (the synchronous audit route, an alternatives rescan):
/// the project's list in the state folder in use.
pub fn sink_for_loose(project_id: Option<&str>) -> SessionSink {
    SessionSink::journaled(loose_list_in(
        &crate::scan_cache::state_dir::dir(),
        project_id,
    ))
}

/// The lists of calls with no run folder that a deletion of `project_id`'s source must read, in
/// `state_dir`: the project's own and the no-project one (it cannot be told apart by project, so
/// any deletion removes what it lists).
pub fn loose_lists_for(state_dir: &Path, project_id: &str) -> Vec<PathBuf> {
    let mut out = vec![loose_list_in(state_dir, Some(project_id))];
    out.push(loose_list_in(state_dir, None));
    out.retain(|p| std::fs::symlink_metadata(p).is_ok());
    out
}

/// The sessions on the list at `path`, or why it could not be read.
pub fn read_list(path: &Path) -> Result<Vec<ModelSession>, String> {
    read_session_list(path).map_err(|e| format!("{} could not be read ({e})", path.display()))
}

/// Add the sessions on the run's own list to `report`'s recorded sessions (those already there
/// stay, an id never twice). How an import carries the list from the run folder to the project.
/// `Err` when the list exists and cannot be read: the import then refuses rather than lose ids.
pub fn merge_run_sessions(
    report: &mut crate::onboard::ScanReport,
    run_dir: &Path,
) -> Result<(), String> {
    for session in read_list(&run_list_path(run_dir))? {
        if !report
            .provenance
            .model_sessions
            .iter()
            .any(|s| s.session_id == session.session_id)
        {
            report.provenance.model_sessions.push(session);
        }
    }
    Ok(())
}
