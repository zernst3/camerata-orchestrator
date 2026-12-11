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
//!   no project has the same file, and it is ONLY that run's: there is no list shared by runs.
//!   Importing the run into a project copies its ids onto the inspection
//!   ([`merge_run_sessions`]).
//! - A call with no run folder (the synchronous audit route, an alternatives rescan) keeps one
//!   list per project in `<state folder>/model-sessions/<project id>.jsonl`. A call with no run
//!   folder AND no project has nowhere to keep a list, so its Claude Code calls are refused.
//!
//! A list that cannot be written refuses the call; a list that cannot be read refuses the
//! deletion step that needed it (never read as empty).

use std::path::{Path, PathBuf};

use camerata_llm::session_sink::{read_session_list, ModelSession, SessionSink, SESSION_LIST_FILE};

/// The folder, inside a state folder, that holds the lists of calls with no run folder.
pub const LOOSE_DIR: &str = "model-sessions";

/// The list inside the run folder `run_dir`.
pub fn run_list_path(run_dir: &Path) -> PathBuf {
    run_dir.join(SESSION_LIST_FILE)
}

/// The sink of the run whose folder is `run_dir`: sessions go on the folder's list. For a caller
/// that holds the folder but not the open store (a recheck's model, built on its first call).
/// The folder is never created here: once a delete has removed the run, a write is refused and no
/// call is made (#940 round 1). A recreated folder would hold only a list, no `run.json`, so no
/// delete, cleanup or "Finish deleting" would ever read the id while its session file remained.
pub fn sink_for_run_dir(run_dir: &Path) -> SessionSink {
    SessionSink::journaled_in_existing_folder(run_list_path(run_dir))
}

/// The sink of a run: its list is the run folder's. A run that has no folder to keep a list in
/// gets a sink that refuses every CLI call (nothing is sent without a list to record it in).
pub fn sink_for_run(store: Option<&crate::run_store::RunStore>) -> SessionSink {
    match store {
        Some(store) => sink_for_run_dir(store.dir()),
        None => SessionSink::refusing(
            "this run could not be saved, so there is no place to keep the list of its Claude \
             Code sessions",
        ),
    }
}

/// A file name for a project id that is safe on any filesystem and never collides with another
/// id's (every byte outside `[A-Za-z0-9-]` is written as `_xx`).
fn file_name_for(id: &str) -> String {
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
pub fn loose_list_in(state_dir: &Path, project_id: &str) -> PathBuf {
    state_dir.join(LOOSE_DIR).join(file_name_for(project_id))
}

/// The sink of a call with no run folder (the synchronous audit route, an alternatives rescan):
/// the project's list in the state folder in use. With no project there is no list to keep, so
/// the sink refuses every Claude Code call (nothing is sent without a place to record it).
pub fn sink_for_loose(project_id: Option<&str>) -> SessionSink {
    match project_id.filter(|id| !id.is_empty()) {
        Some(id) => SessionSink::journaled(loose_list_in(&crate::scan_cache::state_dir::dir(), id)),
        None => SessionSink::refusing(NO_LIST_FOR_CALL),
    }
}

/// Why a call with no run folder and no project is refused on the Claude Code backend.
pub const NO_LIST_FOR_CALL: &str = "this call belongs to no project and no saved run, so there \
     is no place to keep the list of its Claude Code sessions";

/// The list of calls with no run folder that a deletion of `project_id`'s source must read, in
/// `state_dir`: the project's own, when it exists. No other list is read: a run's sessions are
/// removed with that run (or by its own "Delete source"), never by another project's deletion.
pub fn loose_lists_for(state_dir: &Path, project_id: &str) -> Vec<PathBuf> {
    let mut out = vec![loose_list_in(state_dir, project_id)];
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

/// The refusal for a run that would use the Claude Code backend with no saved run to keep its
/// session list in (#889): every `claude -p` call persists its prompt, client source included, in
/// a session file, and "Delete source" can only remove a session it has on a list. `on_cli` is
/// whether the run uses the Claude Code backend; `scripted` is a test's model (nothing launches);
/// `fix` finishes the sentence "Fix: ...". `None` when the run may start.
pub fn refusal_without_run_folder(
    on_cli: bool,
    scripted: bool,
    has_run_folder: bool,
    fix: &str,
) -> Option<String> {
    if !on_cli || scripted || has_run_folder {
        return None;
    }
    Some(format!(
        "This run cannot start on the Claude Code backend: it has no saved run to keep the list \
         of its Claude Code sessions in, so \"Delete source\" could not find them later. Nothing \
         was sent to the model. Fix: {fix}."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> ModelSession {
        ModelSession {
            session_id: id.to_string(),
            cwd: "/work".to_string(),
            created_at: String::new(),
        }
    }

    /// #889 (PO ruling): there is no list shared by runs or calls. A call with no project and no
    /// run folder has nowhere to keep one, so its Claude Code calls are refused.
    #[test]
    fn a_call_with_no_project_and_no_run_folder_is_refused() {
        for project in [None, Some("")] {
            let err = sink_for_loose(project)
                .try_record(session("a"))
                .expect_err("no list to keep");
            assert!(
                err.to_string().contains("no place to keep the list"),
                "{err}"
            );
        }
    }

    #[test]
    fn a_projects_deletion_reads_only_that_projects_own_list() {
        let dir = tempfile::tempdir().unwrap();
        let mine = loose_list_in(dir.path(), "proj-a");
        let other = loose_list_in(dir.path(), "proj-b");
        for list in [&mine, &other] {
            SessionSink::journaled(list)
                .try_record(session("x"))
                .unwrap();
        }
        assert_eq!(loose_lists_for(dir.path(), "proj-a"), [mine]);
        assert!(loose_lists_for(dir.path(), "proj-c").is_empty());
        let shared = dir.path().join(LOOSE_DIR).join("no-project.jsonl");
        assert!(!shared.exists(), "no list is shared by projects");
    }

    #[test]
    fn a_run_with_no_folder_is_refused_only_on_the_claude_code_backend() {
        let fix = "make the state folder writable, then start again";
        let said = refusal_without_run_folder(true, false, false, fix).expect("refused");
        assert!(said.contains("Nothing was sent to the model"), "{said}");
        assert!(said.ends_with(&format!("Fix: {fix}.")), "{said}");
        assert!(refusal_without_run_folder(false, false, false, fix).is_none());
        assert!(refusal_without_run_folder(true, true, false, fix).is_none());
        assert!(refusal_without_run_folder(true, false, true, fix).is_none());
    }
}
