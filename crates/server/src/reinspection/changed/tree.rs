//! The code of one commit: a folder that stands at it, read with the file filter of every
//! inspection. The choice of the files and the run over them both read it here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::client_source::git;
use crate::onboard::count::not_read_reasons;
use crate::onboard::scope::RepoScope;
use crate::reinspection::earlier::CommitId;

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
    not_read: HashMap<String, String>,
}

impl ReadTree {
    /// Why an inspection does not read `path`, which is none of `files`.
    pub fn why_not_read(&self, path: &str) -> String {
        let why = self.not_read.get(path).cloned();
        why.unwrap_or_else(|| "The file is not there.".to_string())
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
    let (folder, excluded) = (tree.folder.clone(), tree.excluded.clone());
    let (walk, not_committed, missing) = git::blocking_until_dropped(move |stop| {
        let walk =
            crate::onboard::read_local_repo_files(&folder, &excluded).map_err(|e| e.to_string())?;
        let changed = not_committed(&folder, stop)?;
        // A file that is missing from the folder cannot be told by the walk.
        let gone = |path: &&String| std::fs::symlink_metadata(folder.join(path)).is_err();
        let missing: Vec<String> = changed.iter().filter(gone).cloned().collect();
        Ok::<_, String>((walk, changed, missing))
    })
    .await
    .unwrap_or_else(|why| Err(format!("reading it stopped ({why})")))
    .map_err(TreeRefused::Unreadable)?;
    // A changed or new path counts when the inspection would read it, or a file below it.
    let is_at = |path: &str, at: &str| {
        path.strip_prefix(at.trim_end_matches('/'))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let mut read: Vec<String> = walk
        .files
        .iter()
        .map(|(path, _)| path)
        .filter(|path| not_committed.iter().any(|at| is_at(path, at)))
        .cloned()
        .chain(missing)
        .collect();
    if !read.is_empty() {
        read.sort();
        read.dedup();
        return Err(TreeRefused::NotCommitted(read));
    }
    Ok(ReadTree {
        not_read: not_read_reasons(&walk),
        files: walk.files,
    })
}

/// Every path of the working tree that differs from the commit, new files included. A file the
/// index hides from the status (assume-unchanged, skip-worktree) counts as different, because
/// nothing can vouch for it.
fn not_committed(folder: &Path, stop: &AtomicBool) -> Result<Vec<String>, String> {
    let failed = |e: &dyn std::fmt::Debug| format!("its changes could not be listed ({e:?})");
    let repo = git::open_trusted(folder)?;
    let index = repo.index_or_empty().map_err(|e| failed(&e))?;
    let hidden = gix::index::entry::Flags::ASSUME_VALID | gix::index::entry::Flags::SKIP_WORKTREE;
    let mut paths: Vec<String> = index
        .entries()
        .iter()
        .filter(|e| e.flags.intersects(hidden))
        .map(|e| e.path(&index).to_string())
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
        paths.push(item.map_err(|e| failed(&e))?.location().to_string());
    }
    Ok(paths)
}
