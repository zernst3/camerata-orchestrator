//! The state of a repo's working tree that decides whether a saved run's stored replies still
//! apply (#735): read in process through gitoxide, so a resume needs no system git.
//!
//! # The digest and its versions
//!
//! A saved run stores a digest of each repo's tree at its start and at its end
//! (`RepoRecord::tree_at_start`, `tree_at_end`); a resume, a rerun and a recheck are refused when
//! the tree now matches neither.
//!
//! - **Version 2** (this reader, `tree-v2:<hex>`): a SHA-256 over every path the status names,
//!   in path order. Each path adds its name and its change between HEAD and the index and
//!   between the index and the working tree. A tracked path adds the working tree's version of
//!   it too: the file's kind with its executable bit when `core.fileMode` is on and a hash of its
//!   bytes or link target, or a submodule's checked-out commit and whether a tracked file in it
//!   changed (git diff's `-dirty`; an untracked file inside counts in the status code only). It
//!   changes exactly when the earlier digest did: the earlier one hashed `git status --porcelain
//!   -z --untracked-files=all` (the same per-path codes) and `git diff HEAD` (the working tree's
//!   version of every tracked path that differs from HEAD). So an untracked file counts by its
//!   path and an ignored file not at all; a change staged again while the working file stays the
//!   same is no change, as before.
//! - **Version 1** (runs saved before #735): the bare hex SHA-256 of git's own output bytes.
//!   Those bytes cannot be rebuilt without git, so a version 1 digest is recognised, never
//!   compared as if it were version 2: the digest of an empty status and an empty diff (a clean
//!   tree, or a folder git could not read) is re-read as "clean", and any other is refused in
//!   plain words (the run was saved with changes, by an earlier version of Camerata, in a form
//!   this one cannot compare; start a new run). See [`compare`].
//!
//! A folder in no repository has no commit, is not clean and has the one digest of "no
//! repository", as before. A repository that IS there but cannot be read is never vouched for:
//! [`TreeState::unread`] carries why, and the check refuses it before any comparison.

use std::path::Path;

use gix::bstr::{BStr, BString, ByteSlice};
use sha2::{Digest, Sha256};

use super::hex;
use crate::client_source::git::{in_a_repository, open_trusted};

/// The prefix of a version 2 digest.
pub(crate) const DIGEST_V2: &str = "tree-v2:";

/// The state of a repo's working tree that decides whether stored replies still apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeState {
    pub commit: Option<String>,
    pub clean: bool,
    /// The versioned digest of the status and the working tree's version of each changed path
    /// (see the module docs).
    pub digest: String,
    /// The paths the status names as changed or new, in path order. Named in the refusal of a
    /// resume, an operator-only message; never stored, never put in a package.
    pub changed: Vec<String>,
    /// Why a repository that is there could not be read. A tree that was not read is never
    /// vouched for: the check refuses it.
    pub unread: Option<String>,
}

/// How a saved digest compares with the tree now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Compared {
    /// The tree is as the digest recorded it.
    Same,
    /// The tree differs.
    Differs,
    /// A version 1 digest of a tree with changes: git's output bytes cannot be rebuilt here, so
    /// it cannot be compared.
    EarlierFormWithChanges,
}

/// The digest of a folder in no repository.
fn no_repository_digest() -> String {
    format!("{DIGEST_V2}{}", hex(&Sha256::digest(b"no repository")))
}

/// The version 1 digest of an empty status and an empty diff: a clean tree, or a folder git
/// could not read.
fn v1_empty_digest() -> String {
    hex(&Sha256::digest([0u8]))
}

/// Compare the `saved` digest (either version) with the tree `now`. `now` must have been read
/// ([`TreeState::unread`] is `None`).
pub(crate) fn compare(saved: &str, now: &TreeState) -> Compared {
    if saved.starts_with(DIGEST_V2) {
        return if saved == now.digest {
            Compared::Same
        } else {
            Compared::Differs
        };
    }
    if saved == v1_empty_digest() {
        // Clean then. "Clean" now, or no repository now as then (git could not read it either).
        return if now.clean || now.digest == no_repository_digest() {
            Compared::Same
        } else {
            Compared::Differs
        };
    }
    Compared::EarlierFormWithChanges
}

/// Read the commit and the tree state of `dir` in process. See the module docs.
pub fn tree_state(dir: &Path) -> TreeState {
    let repo = match open_trusted(dir) {
        Ok(repo) => repo,
        Err(why) if in_a_repository(dir) => return unread(why),
        Err(_) => {
            return TreeState {
                commit: None,
                clean: false,
                digest: no_repository_digest(),
                changed: Vec::new(),
                unread: None,
            }
        }
    };
    match read(&repo) {
        Ok(state) => state,
        Err(why) => unread(why),
    }
}

fn unread(why: String) -> TreeState {
    TreeState {
        commit: None,
        clean: false,
        digest: format!("{DIGEST_V2}unread"),
        changed: Vec::new(),
        unread: Some(why),
    }
}

/// One path the status names: its change between HEAD and the index (`staged`), between the
/// index and the working tree (`unstaged`), whether it is untracked and what a submodule there
/// is checked out at.
#[derive(Default)]
struct PathStatus {
    staged: Option<u8>,
    unstaged: Option<u8>,
    untracked: bool,
    /// `(checked-out commit, a tracked file in it changed)` of a submodule.
    submodule: Option<(Option<gix::ObjectId>, bool)>,
    /// The commit the index records for a submodule.
    index_commit: Option<gix::ObjectId>,
}

fn read(repo: &gix::Repository) -> Result<TreeState, String> {
    use gix::status::index_worktree::Item as WorktreeItem;
    use gix::status::plumbing::index_as_worktree::{Change, EntryStatus};
    use gix::status::Item;

    let commit = repo.head_id().ok().map(|id| id.to_string());
    let failed = |e: &dyn std::fmt::Display| format!("the status could not be read: {e}");
    let status = repo
        .status(gix::progress::Discard)
        .map_err(|e| failed(&e))?
        .untracked_files(gix::status::UntrackedFiles::Files)
        .index_worktree_rewrites(None)
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::Disabled)
        .into_iter(None)
        .map_err(|e| failed(&e))?;
    let mut paths: std::collections::BTreeMap<BString, PathStatus> = Default::default();
    for item in status {
        let item = item.map_err(|e| failed(&e))?;
        match &item {
            Item::TreeIndex(change) => {
                use gix::diff::index::ChangeRef;
                let (code, index_commit) = match change {
                    ChangeRef::Addition { entry_mode, id, .. } => (
                        b'A',
                        entry_mode.is_submodule().then(|| id.clone().into_owned()),
                    ),
                    ChangeRef::Deletion { .. } => (b'D', None),
                    ChangeRef::Modification {
                        previous_entry_mode,
                        entry_mode,
                        id,
                        ..
                    } => {
                        let code = if kind_of(*previous_entry_mode) == kind_of(*entry_mode) {
                            b'M'
                        } else {
                            b'T'
                        };
                        (
                            code,
                            entry_mode.is_submodule().then(|| id.clone().into_owned()),
                        )
                    }
                    ChangeRef::Rewrite { .. } => {
                        return Err("the status paired a rename it was told not to".to_string())
                    }
                };
                let entry = paths.entry(change.location().to_owned()).or_default();
                entry.staged = Some(code);
                entry.index_commit = index_commit;
            }
            Item::IndexWorktree(WorktreeItem::Modification {
                rela_path, status, ..
            }) => {
                let (code, submodule) = match status {
                    EntryStatus::NeedsUpdate(_) => continue,
                    EntryStatus::Conflict { .. } => (b'U', None),
                    EntryStatus::IntentToAdd => (b'A', None),
                    EntryStatus::Change(Change::Removed) => (b'D', None),
                    EntryStatus::Change(Change::Type { .. }) => (b'T', None),
                    EntryStatus::Change(Change::Modification { .. }) => (b'M', None),
                    EntryStatus::Change(Change::SubmoduleModification(sub)) => (
                        b'M',
                        Some((
                            sub.checked_out_head_id,
                            has_tracked_changes(sub.changes.as_deref()),
                        )),
                    ),
                };
                let entry = paths.entry(rela_path.clone()).or_default();
                entry.unstaged = Some(code);
                if submodule.is_some() {
                    entry.submodule = submodule;
                }
            }
            Item::IndexWorktree(WorktreeItem::DirectoryContents { entry, .. }) => {
                if entry.status != gix::dir::entry::Status::Untracked {
                    continue;
                }
                // An untracked folder git names as one entry (a nested repository) keeps its
                // trailing `/`, as git prints it.
                let mut path = entry.rela_path.clone();
                if matches!(
                    entry.disk_kind,
                    Some(gix::dir::entry::Kind::Directory | gix::dir::entry::Kind::Repository)
                ) {
                    path.push(b'/');
                }
                paths.entry(path).or_default().untracked = true;
            }
            Item::IndexWorktree(WorktreeItem::Rewrite { .. }) => {
                return Err("the status paired a rename it was told not to".to_string())
            }
        }
    }

    let workdir = repo.workdir();
    let file_mode = repo
        .config_snapshot()
        .boolean("core.fileMode")
        .unwrap_or(true);
    let mut hasher = Sha256::new();
    let mut changed = Vec::new();
    for (path, status) in &paths {
        hasher.update(path.as_slice());
        hasher.update([0u8]);
        // A path can be both: a file removed from the index and still on disk is a staged
        // deletion and an untracked file, two entries to git.
        if status.staged.is_some() || status.unstaged.is_some() {
            hasher.update([
                status.staged.unwrap_or(b' '),
                status.unstaged.unwrap_or(b' '),
            ]);
            hasher.update([0u8]);
            let version = working_version(workdir, path.as_bstr(), status, file_mode)?;
            hasher.update(&version);
            hasher.update([0u8]);
        }
        if status.untracked {
            hasher.update(b"??");
        }
        hasher.update([0u8]);
        changed.push(path.to_str_lossy().trim_end_matches('/').to_string());
    }
    changed.sort();
    changed.dedup();
    Ok(TreeState {
        commit,
        clean: paths.is_empty(),
        digest: format!("{DIGEST_V2}{}", hex(&hasher.finalize())),
        changed,
        unread: None,
    })
}

/// A file, a link or a submodule: the kinds whose change git calls a type change.
fn kind_of(mode: gix::index::entry::Mode) -> u8 {
    if mode.is_submodule() {
        b'c'
    } else if mode == gix::index::entry::Mode::SYMLINK {
        b'l'
    } else {
        b'f'
    }
}

/// Whether a submodule's own status names a change to a tracked file: what `git diff` marks
/// `-dirty`. An untracked file inside the submodule changes the status line only (the code
/// `M`), never the diff, so it is not counted here.
fn has_tracked_changes(changes: Option<&[gix::status::Item]>) -> bool {
    use gix::status::index_worktree::Item as WorktreeItem;
    changes.unwrap_or_default().iter().any(|item| {
        !matches!(
            item,
            gix::status::Item::IndexWorktree(WorktreeItem::DirectoryContents { .. })
        )
    })
}

/// The working tree's version of the tracked `path`, as `git diff HEAD` shows it: absent, a
/// submodule's checked-out commit and whether a tracked file in it changed, a link's target or a file's bytes
/// (with its executable bit when `core.fileMode` is on).
fn working_version(
    workdir: Option<&Path>,
    path: &BStr,
    status: &PathStatus,
    file_mode: bool,
) -> Result<Vec<u8>, String> {
    if let Some((head, dirty)) = &status.submodule {
        let mut out = b"submodule ".to_vec();
        out.extend_from_slice(head.map(|h| h.to_string()).unwrap_or_default().as_bytes());
        out.push(if *dirty { b'+' } else { b'=' });
        return Ok(out);
    }
    if let Some(commit) = &status.index_commit {
        return Ok(format!("submodule {commit}=").into_bytes());
    }
    // Deleted from the index and not put back: no longer tracked, whatever is on disk.
    if status.staged == Some(b'D') && status.unstaged.is_none() {
        return Ok(b"absent".to_vec());
    }
    let Some(workdir) = workdir else {
        return Ok(b"absent".to_vec());
    };
    let relative = gix::path::from_bstr(path)
        .map_err(|_| format!("{path} is not a path this system can open"))?;
    let full = workdir.join(relative);
    let unreadable = |e: std::io::Error| format!("{path} could not be read: {e}");
    let meta = match std::fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(b"absent".to_vec()),
        Err(e) => return Err(unreadable(e)),
    };
    let mut out = Vec::new();
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(&full).map_err(unreadable)?;
        out.extend_from_slice(b"link ");
        out.extend_from_slice(&Sha256::digest(target.as_os_str().as_encoded_bytes()));
    } else if meta.is_file() {
        let executable = file_mode && is_executable(&meta);
        out.extend_from_slice(if executable { b"exec " } else { b"file " });
        out.extend_from_slice(&Sha256::digest(std::fs::read(&full).map_err(unreadable)?));
    } else {
        out.extend_from_slice(b"other");
    }
    Ok(out)
}

#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_meta: &std::fs::Metadata) -> bool {
    false
}
