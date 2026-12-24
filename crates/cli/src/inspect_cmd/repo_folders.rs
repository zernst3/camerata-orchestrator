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
//! Fail closed: a resume, a rerun or a recheck (`--recheck-saved`) whose saved folder is relative
//! (a run saved before this rule) or no longer there is refused in a plain sentence that names the
//! folder.
//!
//! A saved folder may be reached through a link (#897). The run also records the folder each one
//! led to when it started (`RepoRecord::resolved`), so the release gate keeps both forms as
//! operator roots ([`operator_roots`]). The tree check refuses a resume, a rerun or a recheck whose
//! folder leads somewhere else now (`run_store::check_repo_trees`).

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

/// The folders the release gate keeps out of the client files for a run (#557, #592, #897): each
/// repo folder as the run saved it, then each folder in `resolved` (the folders those led to,
/// every link followed) that is not already listed. Pass the folders read when this attempt
/// started ([`resolved_folders`]) and the ones the run recorded at its first start
/// ([`recorded_folders`]): a link moved later, even during the run, leaves the folder the run read
/// covered. The gate adds each folder as it resolves at export time as well
/// (`release_gate::operator_paths::roots`).
pub fn operator_roots(args: &InspectArgs, resolved: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = args.repo_dirs();
    for folder in resolved {
        if !roots.contains(folder) {
            roots.push(folder.clone());
        }
    }
    roots
}

/// The folder each repo folder of `args` leads to now, every link followed. A folder that leads
/// nowhere is left out: the run reads no such folder, and its saved form stays a root.
pub fn resolved_folders(args: &InspectArgs) -> Vec<PathBuf> {
    args.repo_dirs()
        .iter()
        .filter_map(|dir| dir.canonicalize().ok())
        .collect()
}

/// The folders a saved run's `repos` recorded their repo folders leading to when it started
/// (`RepoRecord::resolved`, #897). A run saved before #897 recorded none: the tree check
/// (`run_store::check_repo_trees`) accepts it only while its saved path has no link in it, so the
/// saved path is then the folder read.
pub fn recorded_folders(repos: &[camerata_server::run_store::RepoRecord]) -> Vec<PathBuf> {
    repos
        .iter()
        .filter_map(|repo| repo.resolved.as_deref().map(PathBuf::from))
        .collect()
}

/// The folders a run's repo folders led to (#897): those read as this attempt started
/// (`at_start`, from [`resolved_folders`]), then those the saved run `store` recorded at its first
/// start.
pub(super) fn resolved_folders_of_run(
    at_start: &[PathBuf],
    store: Option<&std::sync::Arc<camerata_server::run_store::RunStore>>,
) -> Vec<PathBuf> {
    let mut folders = at_start.to_vec();
    if let Some(store) = store {
        folders.extend(recorded_folders(&store.record().repos));
    }
    folders
}

/// Refuse, by name, a saved run that is a pass of `camerata repeatability` (#939). Such a run
/// (`RunOrigin::Repeatability`, #907) is a measurement with no report and saved no inspection
/// arguments (nor did an inspection of `camerata prove-rule`), so `flag` (`--resume`, `--rerun-deterministic` or `--recheck-saved`) has nothing to
/// carry on. The sentence says what it is and what to run instead, before the saved arguments are
/// read: without it the user read only that the run "did not save the arguments it was started
/// with". Called beside the cockpit origin check of each of the three.
pub(super) fn refuse_repeatability_pass(
    run_id: &str,
    origin: camerata_server::run_store::RunOrigin,
    flag: &str,
) -> Result<(), InspectError> {
    use camerata_server::run_store::RunOrigin;
    if origin == RunOrigin::RuleProof {
        return Err(InspectError::Failed(format!(
            "run {run_id} is an inspection of `camerata prove-rule`: it proves one rule on a small \
             made-up case and writes no report, so `camerata inspect {flag}` has nothing to carry \
             on. To try the rule again, run `camerata prove-rule` again. `camerata run \
             delete-source --run {run_id}` removes its Claude Code sessions"
        )));
    }
    if origin != RunOrigin::Repeatability {
        return Ok(());
    }
    Err(InspectError::Failed(format!(
        "run {run_id} is a pass of `camerata repeatability`: it measures how much the findings \
         drift between passes and writes no report, so `camerata inspect {flag}` has nothing to \
         carry on. To measure again, run `camerata repeatability` again; for a report, start an \
         inspection with `camerata inspect`. `camerata run delete-source --run {run_id}` removes \
         the pass's Claude Code sessions"
    )))
}

/// The arguments the saved run `run_id` started with (`saved` is its record's `args`), for a
/// resume, a rerun or a recheck, with every repo folder checked: it was saved absolute and it is a
/// folder now. THE one place a resume, a rerun and a recheck restore a run's arguments.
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
                "run {run_id} saved its repository folder as the relative path {}, so Camerata \
                 cannot tell which folder the run read or keep that folder out of the client \
                 files. Start a new run",
                dir.display()
            )));
        }
        if !dir.is_dir() {
            return Err(InspectError::Failed(format!(
                "run {run_id} read the repository folder {}, which is not there now, so the run \
                 cannot be resumed, rerun or rechecked. Put the folder back where it was or start \
                 a new run",
                dir.display()
            )));
        }
    }
    Ok(())
}

/// The name a `--repo .` went by before #592: `.` has no last part.
const OLD_DOT_NAME: &str = "repo";

/// Whether `dir` was typed as `.` (`.` or `./`, alone or joined to the folder the run started in):
/// its last part as typed is `.`, which [`Path::components`] drops, so the text is read.
fn typed_as_dot(dir: &Path) -> bool {
    let text = dir.to_string_lossy();
    let text = text.trim_end_matches(std::path::MAIN_SEPARATOR);
    text == "." || text.ends_with(&format!("{}.", std::path::MAIN_SEPARATOR))
}

/// The start `refusal` with advice for each exclusion pattern in it written against the name a
/// `--repo .` went by before #592 (the PO ruling: refused loudly, naming the pattern and how to
/// rewrite it). Only a lone repo given as `.` with no `--repo-name` changed its name, so only that
/// run gets the advice; every other refusal is returned as it is.
pub(super) fn with_rename_advice(
    refusal: String,
    args: &InspectArgs,
    names: &[String],
    patterns: &[String],
) -> String {
    let [name] = names else {
        return refusal;
    };
    if !args.also_repos.is_empty()
        || !args.repo_names.is_empty()
        || !typed_as_dot(&args.repo)
        || name == OLD_DOT_NAME
    {
        return refusal;
    }
    let advice: Vec<String> = patterns
        .iter()
        .filter(|p| refusal.contains(&format!("\"{p}\"")))
        .filter_map(|p| {
            let rest = p.strip_prefix(OLD_DOT_NAME)?.strip_prefix('/')?;
            Some(format!(
                "\"{p}\" names the repo {OLD_DOT_NAME}, but --repo . is now named for its folder, \
                 {name}. Write it as \"{name}/{rest}\""
            ))
        })
        .collect();
    if advice.is_empty() {
        refusal
    } else {
        format!("{refusal} {}", advice.join(". "))
    }
}

#[cfg(test)]
#[path = "repo_folders_tests.rs"]
mod tests;
