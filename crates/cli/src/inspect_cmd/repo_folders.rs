//! The repo folders a run reads, fixed when it starts (#592, after #557).
//!
//! `--repo` may be given relative to the folder the command runs in. The run reads that folder,
//! saves its arguments for a resume, and hands the folder to the release gate as an operator root
//! (no client file may name it). A path saved as typed would be read again against whatever folder
//! a resume runs from: the clone folder the run read would drop out of the gate's check, and the
//! resume could read a different folder of the same name. So a new run makes every repo folder
//! absolute against the folder it starts in before anything reads or saves it, and a resume or a
//! rerun uses the saved folder as it is, never against its own current folder.
//!
//! Fail closed: a resume whose saved folder is relative (a run saved before this rule) or no
//! longer there is refused in a plain sentence that names the folder.

use std::path::{Path, PathBuf};

use super::{InspectArgs, InspectError};

/// `args` with every repo folder absolute, for the pipeline. A new run (`resumed` is `None`) joins
/// a relative folder to the folder the command runs in. A resume or a rerun of the saved run
/// `resumed` changes nothing: its folders were saved absolute and are checked again here, so a
/// relative one is refused rather than read against this process's current folder.
pub(super) fn pinned(
    mut args: InspectArgs,
    resumed: Option<&str>,
) -> Result<InspectArgs, InspectError> {
    if let Some(run_id) = resumed {
        check_saved_folders(run_id, &args)?;
        return Ok(args);
    }
    if args.repo_dirs().iter().all(|dir| dir.is_absolute()) {
        return Ok(args);
    }
    let start = std::env::current_dir().map_err(|e| {
        InspectError::Failed(format!(
            "a --repo folder was given as a relative path, and the folder this command runs in \
             could not be read ({e}), so the run cannot record which folder it reads. Give the \
             --repo folder as an absolute path"
        ))
    })?;
    args.repo = absolute_in(&start, &args.repo);
    for dir in &mut args.also_repos {
        *dir = absolute_in(&start, dir);
    }
    Ok(args)
}

/// `dir` joined to the folder this command runs in when it is relative, as a new run saves it;
/// `dir` as typed when it is absolute or the current folder cannot be read. `camerata count` names
/// a repo from this path too, so an exclusion pattern means the same files in both commands.
pub fn joined_to_current_folder(dir: &Path) -> PathBuf {
    match std::env::current_dir() {
        Ok(start) => absolute_in(&start, dir),
        Err(_) => dir.to_path_buf(),
    }
}

/// `dir` as an absolute path: itself when it is one, else joined to `start`. Joined, not resolved:
/// a symbolic link in the path is kept, and the folder's own name (which names the repo when
/// `--repo-name` is not given) is the last part as typed. One case names differently from the path
/// as typed: `--repo .` has no last part, so it was named `repo`; joined, it is named for the
/// folder it names, as [`super::source_name`] documents.
fn absolute_in(start: &Path, dir: &Path) -> PathBuf {
    if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        start.join(dir)
    }
}

/// The arguments the saved run `run_id` started with (`saved` is its record's `args`), for a
/// resume or a rerun, with every repo folder checked: it was saved absolute and it is a folder
/// now. THE one place a resume and a rerun restore a run's arguments.
pub fn saved_args(run_id: &str, saved: &serde_json::Value) -> Result<InspectArgs, InspectError> {
    let args: InspectArgs = serde_json::from_value(saved.clone()).map_err(|e| {
        InspectError::Failed(format!(
            "run {run_id} did not save the arguments it was started with ({e}); start a new run"
        ))
    })?;
    check_saved_folders(run_id, &args)?;
    Ok(args)
}

/// Refuse, naming the folder, a saved repo folder that is relative or is not a folder now.
fn check_saved_folders(run_id: &str, args: &InspectArgs) -> Result<(), InspectError> {
    for dir in args.repo_dirs() {
        if !dir.is_absolute() {
            return Err(InspectError::Failed(format!(
                "run {run_id} saved its repository folder as the relative path {}, so a resume \
                 cannot tell which folder the run read or keep that folder out of the client \
                 files. Start a new run",
                dir.display()
            )));
        }
        if !dir.is_dir() {
            return Err(InspectError::Failed(format!(
                "run {run_id} read the repository folder {}, which is not there now, so the run \
                 cannot be resumed. Put the folder back where it was or start a new run",
                dir.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "repo_folders_tests.rs"]
mod tests;
