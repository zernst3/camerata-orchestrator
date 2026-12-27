//! The code of one commit: a folder that stands at it, read with the file filter of every
//! inspection. The choice of the files and the run over them both read it here.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::client_source::git;
use crate::onboard::count::not_read_reasons;
use crate::onboard::files::{extra_exclude_dirs, is_admissible_text, is_noise_path, ExtractedRepo};
use crate::onboard::left_out_names::LeftOutNames;
use crate::onboard::scope::RepoScope;
use crate::reinspection::earlier::CommitId;
use crate::repo_path_rule::{enclosing_root, not_root_reason};

/// The code to read: any checkout of the repository that stands at the commit.
#[derive(Debug, Clone)]
pub struct Tree {
    pub folder: PathBuf,
    pub commit: CommitId,
    /// The files the project excluded by agreement.
    pub excluded: RepoScope,
}

/// Why the folder is not the code of the commit.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TreeRefused {
    #[error("The folder does not hold a Git repository with a commit.")]
    NoCommit,
    /// Git names the paths from the root, so in a folder below it every changed path would read as
    /// a file that no inspection reads.
    #[error("{0}.")]
    NotTheRoot(String),
    #[error("The folder is at the commit {found}, not at {}.", wanted.as_str())]
    OtherCommit { wanted: CommitId, found: String },
    #[error("The folder has changes that are not in the commit: {}.", listed(.0))]
    NotCommitted(Vec<String>),
    #[error("The folder could not be read: {0}.")]
    Unreadable(String),
}

/// The first few paths, and how many more there are.
fn listed(paths: &[String]) -> String {
    const SHOWN: usize = 3;
    let first = paths.iter().take(SHOWN).cloned().collect::<Vec<_>>();
    let first = first.join(", ");
    match paths.len().saturating_sub(SHOWN) {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}

/// The files of the repository an inspection reads, and why it does not read the others.
pub(crate) struct ReadTree {
    pub files: Vec<(String, String)>,
    /// What the reviewer is told about the others: their names.
    pub left_out: LeftOutNames,
    not_read: HashMap<String, String>,
    /// Every file of the commit.
    in_commit: HashSet<String>,
}

impl ReadTree {
    /// Why an inspection does not read `path`, which is none of `files`.
    pub fn why_not_read(&self, path: &str) -> String {
        if let Some(why) = self.not_read.get(path) {
            return why.clone();
        }
        // The walk leaves some files out without a reason: lockfiles, links, a folder of build
        // output. The commit tells whether the file is there, also when its name is not text.
        let why = if self.in_commit.contains(path) {
            "An inspection does not read this file."
        } else {
            "The commit does not hold this file."
        };
        why.to_string()
    }
}

/// Read the folder, after a check that it holds the code of the commit and nothing else: a problem
/// at a line nobody committed could not be found again.
pub(crate) async fn read(tree: &Tree) -> Result<ReadTree, TreeRefused> {
    let head = git::head_sha(&tree.folder)
        .await
        .ok_or(TreeRefused::NoCommit)?;
    if head != tree.commit.as_str() {
        return Err(TreeRefused::OtherCommit {
            wanted: tree.commit.clone(),
            found: head,
        });
    }
    match enclosing_root(&tree.folder).await {
        Ok(None) => {}
        Ok(Some(root)) => {
            return Err(TreeRefused::NotTheRoot(not_root_reason(
                &tree.folder,
                &root,
            )))
        }
        Err(why) => return Err(TreeRefused::Unreadable(why)),
    }
    let (folder, excluded) = (tree.folder.clone(), tree.excluded.clone());
    let commit = tree.commit.clone();
    let (mut walk, compared, extra_dirs) = git::blocking_until_dropped(move |stop| {
        let walk =
            crate::onboard::read_local_repo_files(&folder, &excluded).map_err(|e| e.to_string())?;
        let compared = compared_with(&commit, &folder, stop)?;
        Ok::<_, String>((walk, compared, extra_exclude_dirs()))
    })
    .await
    .unwrap_or_else(|why| Err(format!("reading it stopped ({why})")))
    .map_err(TreeRefused::Unreadable)?;
    let Comparison {
        in_commit,
        submodules,
        differs,
    } = compared;
    // A file that was read is the commit's own when the commit has it and it does not differ. What
    // git ignores and the walk does not is in no list of differences.
    let differs_at: HashSet<&str> = differs.iter().map(|at| at.trim_end_matches('/')).collect();
    let own = |path: &str| {
        let mut at = std::iter::successors(Some(path), |path| {
            path.rsplit_once('/').map(|(folder, _)| folder)
        });
        in_commit.contains(path) && !at.any(|at| differs_at.contains(at))
    };
    let read = walk.files.iter().map(|(path, _)| path);
    let not_own = read.filter(|path| !own(path));
    // A file of the commit that differs and was not read: it is gone, or something else stands in
    // its place. It counts when an inspection would read it by its name, so a lockfile does not.
    let by_name = |path: &str| {
        is_admissible_text(path)
            && !is_noise_path(path, &extra_dirs)
            && !tree.excluded.excludes(path)
    };
    let lost = differs
        .iter()
        .filter(|path| submodules.contains(*path) || (in_commit.contains(*path) && by_name(path)));
    let not_committed: BTreeSet<&String> = not_own.chain(lost).collect();
    if !not_committed.is_empty() {
        let paths = not_committed.into_iter().cloned().collect();
        return Err(TreeRefused::NotCommitted(paths));
    }
    let not_read = not_read_reasons(&walk);
    keep_what_is_committed(&mut walk, &in_commit);
    Ok(ReadTree {
        left_out: LeftOutNames::of(&walk),
        not_read,
        files: walk.files,
        in_commit,
    })
}

/// Take what the commit does not hold off the lists of files that were not read, such as build
/// output on this machine or a lockfile nobody committed. The reviewer is told that the files on
/// them are in the repository, and another checkout of the commit has to give the same names.
fn keep_what_is_committed(walk: &mut ExtractedRepo, in_commit: &HashSet<String>) {
    for paths in [
        &mut walk.excluded_noise_paths,
        &mut walk.generated,
        &mut walk.lockfiles,
        &mut walk.not_inspected,
        &mut walk.skipped_beyond_cap,
        &mut walk.skipped_long_line,
        &mut walk.skipped_oversize,
        &mut walk.skipped_too_deep,
        &mut walk.skipped_unreadable,
        &mut walk.symlinks,
        &mut walk.too_deep_on_disk,
        &mut walk.unrecognized,
    ] {
        paths.retain(|path| in_commit.contains(path));
    }
}

/// The commit, and what differs from it in the folder.
struct Comparison {
    /// Every file of the commit.
    in_commit: HashSet<String>,
    submodules: HashSet<String>,
    /// Every path that differs, new files included. A file the index hides from the status
    /// (assume-unchanged, skip-worktree) counts as different, because nothing can vouch for it.
    differs: Vec<String>,
}

fn compared_with(
    commit: &CommitId,
    folder: &Path,
    stop: &AtomicBool,
) -> Result<Comparison, String> {
    let failed = |e: &dyn std::fmt::Debug| format!("its changes could not be listed ({e:?})");
    let repo = git::open_trusted(folder)?;
    // The files come from the commit and not from the index, which can lack a file that both the
    // commit and the folder have. A name that is not text reads the way the comparison of the
    // commits writes it.
    let id = gix::ObjectId::from_hex(commit.as_str().as_bytes()).map_err(|e| failed(&e))?;
    let found = repo.find_commit(id).map_err(|e| failed(&e))?;
    let tree = found.tree_id().map_err(|e| failed(&e))?;
    let committed = repo.index_from_tree(&tree).map_err(|e| failed(&e))?;
    let (mut in_commit, mut submodules) = (HashSet::new(), HashSet::new());
    for entry in committed.entries() {
        let name = String::from_utf8_lossy(entry.path(&committed)).into_owned();
        if entry.mode.is_submodule() {
            submodules.insert(name.clone());
        }
        in_commit.insert(name);
    }
    let index = repo.index_or_empty().map_err(|e| failed(&e))?;
    let hidden = gix::index::entry::Flags::ASSUME_VALID | gix::index::entry::Flags::SKIP_WORKTREE;
    let mut differs: Vec<String> = index
        .entries()
        .iter()
        .filter(|e| e.flags.intersects(hidden))
        .map(|e| String::from_utf8_lossy(e.path(&index)).into_owned())
        .collect();
    let status = repo
        .status(gix::progress::Discard)
        .map_err(|e| failed(&e))?
        .untracked_files(gix::status::UntrackedFiles::Files)
        .index_worktree_rewrites(None)
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::Disabled)
        .into_iter(None)
        .map_err(|e| failed(&e))?;
    for item in status {
        if stop.load(Ordering::Relaxed) {
            return Err("reading it stopped".to_string());
        }
        differs.push(item.map_err(|e| failed(&e))?.location().to_string());
    }
    Ok(Comparison {
        in_commit,
        submodules,
        differs,
    })
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
