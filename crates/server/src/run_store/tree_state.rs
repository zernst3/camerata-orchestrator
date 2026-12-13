//! The state of a repo's working tree that decides whether a saved run's stored replies still
//! apply (#735): read in process through gitoxide, so a resume needs no system git.
//!
//! # The digest and its versions
//!
//! A saved run stores a digest of each repo's tree at its start and at its end
//! (`RepoRecord::tree_at_start`, `tree_at_end`); a resume, a rerun and a recheck are refused when
//! the tree now matches neither.
//!
//! - **Version 3** (this reader, `tree-v3:<hex>`, #987): version 2 and, for every untracked path,
//!   its content: a file's kind with its executable bit when `core.fileMode` is on and a hash of
//!   its bytes or link target, and for an untracked repository inside the tree (git names it as one
//!   folder) its commit and its own version 3 digest. Every submodule in the index adds its own
//!   version 3 digest, whatever its `ignore` setting (the status follows `ignore` in `.gitmodules`
//!   and `diff.ignoreSubmodules`, which can hide an edit inside a submodule), so a tracked edit and
//!   an untracked file inside it count by content as well. So an
//!   untracked file edited between attempts is a change, which git's status does not show: this
//!   guard is stricter than git. An ignored file still does not count.
//! - **Version 2** (`tree-v2:<hex>`, runs saved between #735 and #987): a SHA-256 over every path
//!   the status names, in path order. Each path adds its name and its change between HEAD and the
//!   index and between the index and the working tree. A tracked path adds the working tree's
//!   version of it too: the file's kind with its executable bit when `core.fileMode` is on and a
//!   hash of its bytes or link target, or a submodule's checked-out commit and whether a tracked
//!   file in it changed (git diff's `-dirty`; an untracked file inside counts in the status code
//!   only). It changes exactly when the version 1 digest did: an untracked file counts by its path
//!   only. This reader still computes it, so a version 2 digest is compared with the tree now
//!   under its own rule, then read under the content rule: it matches only when the tree has no
//!   untracked file now. With an untracked file it is refused in plain words, because the digest
//!   holds no content to compare (the run was saved by an earlier version of Camerata; start a
//!   new run). See [`compare`].
//! - **Version 1** (runs saved before #735): the bare hex SHA-256 of git's own output bytes.
//!   Those bytes cannot be rebuilt without git, so a version 1 digest is recognised, never
//!   compared as if it were a later version: the digest of an empty status and an empty diff (a
//!   clean tree, or a folder git could not read) is re-read as "clean", and any other is refused
//!   in plain words (the run was saved with changes, by an earlier version of Camerata, in a form
//!   this one cannot compare; start a new run).
//!
//! Neither version 1 nor version 2 recorded the files in a submodule, so a run holding either is
//! refused whenever the index holds a submodule, changed or not: a new inspection is needed (the
//! ruling on review round 4 of #987).
//!
//! # Files git is told never to look at (#1131)
//!
//! The status skips a tracked file whose index entry is marked assume-unchanged or skip-worktree,
//! whatever is on disk. Version 3 reads each such file by its content (absent, a link's target or
//! a file's bytes, never following a link), so an edit to one is a change. Neither earlier version
//! recorded that content, so a run holding either is refused, with the count, whenever the index
//! holds one ([`Compared::EarlierFormFlagged`]). A file that cannot be read makes the tree unread.
//!
//! A folder in no repository has no commit, is not clean and has the one digest of "no
//! repository", as before. A repository that IS there but cannot be read (an untracked file that
//! cannot be read among it) is never vouched for: [`TreeState::unread`] carries why, and the check
//! refuses it before any comparison.
//!
//! # The folder the path leads to
//!
//! [`TreeState::resolved`] is the folder the repo's path leads to when it is read, every link in
//! it followed (#897). A run records it at its start, and the check refuses a tree whose path
//! leads to another folder now: a link moved to a second clone of the same commit passes the
//! digest, but the run never read that clone. A run saved before #897 recorded none, so it holds
//! a version 1 or version 2 digest: it reaches [`compare`] only when its saved path has no link in
//! it now (`run_store::check_repo_folder`), and is refused otherwise.

use std::path::Path;

use gix::bstr::{BStr, BString, ByteSlice};
use sha2::{Digest, Sha256};

use super::hex;
use crate::client_source::git::{in_a_repository, open_trusted};

/// The prefix of a version 3 digest: the form this reader writes.
pub(crate) const DIGEST_V3: &str = "tree-v3:";

/// The prefix of a version 2 digest, compared under its own rule (see the module docs).
pub(crate) const DIGEST_V2: &str = "tree-v2:";

/// The state of a repo's working tree that decides whether stored replies still apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeState {
    pub commit: Option<String>,
    pub clean: bool,
    /// The version 3 digest of the status, the working tree's version of each changed path and
    /// the content of each untracked path (see the module docs).
    pub digest: String,
    /// The version 2 digest of the same tree, to compare a run saved in that form.
    pub(crate) digest_v2: String,
    /// Whether the status names an untracked path: a version 2 digest cannot vouch for its
    /// content.
    pub(crate) untracked: bool,
    /// Whether the index holds a submodule. A version 1 or version 2 digest never recorded the files
    /// in one, so it cannot vouch for them (the ruling on review round 4 of #987).
    pub(crate) submodules: bool,
    /// How many tracked files the index marks assume-unchanged or skip-worktree (#1131). Git's
    /// status never reads them, so a version 1 or version 2 digest cannot vouch for them.
    pub(crate) flagged: usize,
    /// The folder the repo's path leads to, every link followed (#897). `None` when the path
    /// leads nowhere.
    pub resolved: Option<String>,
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
    /// A version 2 digest that matches the tree now by path, while the tree has an untracked
    /// path: version 2 holds no content, so whether that file was edited cannot be told.
    EarlierFormUntracked,
    /// A version 1 or version 2 digest while the index holds a submodule: neither recorded the
    /// files in a submodule (git's view: a commit and whether it is dirty, or nothing at all under
    /// an `ignore` setting), so whether one changed cannot be told, even with the tree unchanged.
    EarlierFormSubmodule,
    /// A version 1 or version 2 digest while the index holds this many tracked files marked
    /// assume-unchanged or skip-worktree (#1131): git's status never reads such a file and neither
    /// version recorded its content, so whether one changed cannot be told, even with the tree
    /// otherwise unchanged.
    EarlierFormFlagged(usize),
}

/// The digest of a folder in no repository, in the version 3 form (`prefix` [`DIGEST_V3`]) or
/// the version 2 form.
fn no_repository_digest(prefix: &str) -> String {
    format!("{prefix}{}", hex(&Sha256::digest(b"no repository")))
}

/// The version 1 digest of an empty status and an empty diff: a clean tree, or a folder git
/// could not read.
fn v1_empty_digest() -> String {
    hex(&Sha256::digest([0u8]))
}

/// Compare the `saved` digest (any version) with the tree `now`. `now` must have been read
/// ([`TreeState::unread`] is `None`).
pub(crate) fn compare(saved: &str, now: &TreeState) -> Compared {
    if saved.starts_with(DIGEST_V3) {
        return if saved == now.digest {
            Compared::Same
        } else {
            Compared::Differs
        };
    }
    // Version 1 and version 2 never recorded the files in a submodule: refused while the index
    // holds one, changed or not (the ruling on review round 4 of #987, as the re-scan does).
    if now.submodules {
        return Compared::EarlierFormSubmodule;
    }
    // The same for a tracked file git is told never to look at (#1131).
    if now.flagged > 0 {
        return Compared::EarlierFormFlagged(now.flagged);
    }
    if saved.starts_with(DIGEST_V2) {
        return if saved != now.digest_v2 {
            Compared::Differs
        } else if now.untracked {
            Compared::EarlierFormUntracked
        } else {
            Compared::Same
        };
    }
    if saved == v1_empty_digest() {
        // Clean then. "Clean" now, or no repository now as then (git could not read it either).
        return if now.clean || now.digest == no_repository_digest(DIGEST_V3) {
            Compared::Same
        } else {
            Compared::Differs
        };
    }
    Compared::EarlierFormWithChanges
}

/// Read the commit and the tree state of `dir` in process. See the module docs.
pub fn tree_state(dir: &Path) -> TreeState {
    let resolved = dir
        .canonicalize()
        .ok()
        .map(|folder| folder.to_string_lossy().into_owned());
    let repo = match open_trusted(dir) {
        Ok(repo) => repo,
        Err(why) if in_a_repository(dir) => return unread(why, resolved),
        Err(_) => {
            return TreeState {
                commit: None,
                clean: false,
                digest: no_repository_digest(DIGEST_V3),
                digest_v2: no_repository_digest(DIGEST_V2),
                untracked: false,
                submodules: false,
                flagged: 0,
                resolved,
                changed: Vec::new(),
                unread: None,
            }
        }
    };
    match read(&repo) {
        Ok(state) => TreeState { resolved, ..state },
        Err(why) => unread(why, resolved),
    }
}

fn unread(why: String, resolved: Option<String>) -> TreeState {
    TreeState {
        commit: None,
        clean: false,
        digest: format!("{DIGEST_V3}unread"),
        digest_v2: format!("{DIGEST_V2}unread"),
        untracked: false,
        submodules: false,
        flagged: 0,
        resolved,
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
    /// An untracked folder git names as one entry is a repository of its own.
    untracked_repository: bool,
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
                let status = paths.entry(path).or_default();
                status.untracked = true;
                status.untracked_repository =
                    entry.disk_kind == Some(gix::dir::entry::Kind::Repository);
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
    // Version 2 (git's own view: an untracked path by its name) and version 3 (that and the
    // content of every untracked path; every submodule in the index follows the loop), in one pass.
    let mut v2 = Sha256::new();
    let mut v3 = Sha256::new();
    let mut changed = Vec::new();
    let mut untracked = false;
    for (path, status) in &paths {
        let mut both = |bytes: &[u8]| {
            v2.update(bytes);
            v3.update(bytes);
        };
        both(path.as_slice());
        both(&[0u8]);
        // A path can be both: a file removed from the index and still on disk is a staged
        // deletion and an untracked file, two entries to git.
        if status.staged.is_some() || status.unstaged.is_some() {
            both(&[
                status.staged.unwrap_or(b' '),
                status.unstaged.unwrap_or(b' '),
            ]);
            both(&[0u8]);
            let version = working_version(workdir, path.as_bstr(), status, file_mode)?;
            both(&version);
            both(&[0u8]);
        }
        if status.untracked {
            untracked = true;
            v2.update(b"??");
            v3.update(b"??");
            v3.update(untracked_content(
                workdir,
                path.as_bstr(),
                status,
                file_mode,
            )?);
        }
        v2.update([0u8]);
        v3.update([0u8]);
        changed.push(path.to_str_lossy().trim_end_matches('/').to_string());
    }
    // Every submodule in the index, by its content, whatever the status said (review round 3 of
    // #987): the status follows `ignore` in `.gitmodules` and `diff.ignoreSubmodules`, which can
    // hide an edit inside a submodule or the whole submodule, and reads a nested submodule with
    // its own settings. `repository_content` reads the submodule with this same function, so a
    // nested one is covered at every level. Version 2 keeps git's view, so it is not touched.
    let index = repo
        .index_or_empty()
        .map_err(|e| format!("the index could not be read: {e}"))?;
    let mut submodule_changed = false;
    let mut submodules = false;
    for entry in index.entries().iter().filter(|e| e.mode.is_submodule()) {
        submodules = true;
        let path = entry.path(&index);
        let submodule = submodule_content(workdir, path, file_mode, &entry.id)?;
        v3.update(b"gitlink\0");
        v3.update(path.as_bytes());
        v3.update([0u8]);
        v3.update(&submodule.content);
        v3.update([0u8]);
        if !submodule.as_the_index_has_it {
            submodule_changed = true;
            changed.push(path.to_str_lossy().to_string());
        }
    }
    // Every tracked file the index marks assume-unchanged or skip-worktree, by its content, whatever
    // the status says (#1131): gitoxide's status skips such an entry whatever is on disk, so an
    // edit to the file never reaches the loop above. Version 2 keeps git's view, so it is not
    // touched; a run saved in that form (or version 1) is refused while the index holds one.
    let mut flagged = 0;
    let mut last: Option<&BStr> = None;
    let hidden = gix::index::entry::Flags::ASSUME_VALID | gix::index::entry::Flags::SKIP_WORKTREE;
    for entry in index
        .entries()
        .iter()
        .filter(|e| !e.mode.is_submodule() && e.flags.intersects(hidden))
    {
        let path = entry.path(&index);
        // A path in conflict has one entry per stage: it is one file.
        if last == Some(path) {
            continue;
        }
        last = Some(path);
        flagged += 1;
        let content = flagged_content(workdir, path, file_mode)?;
        v3.update(b"flagged\0");
        v3.update(path.as_bytes());
        v3.update([0u8]);
        v3.update(&content);
        v3.update([0u8]);
    }
    changed.sort();
    changed.dedup();
    Ok(TreeState {
        commit,
        clean: paths.is_empty() && !submodule_changed,
        digest: format!("{DIGEST_V3}{}", hex(&v3.finalize())),
        digest_v2: format!("{DIGEST_V2}{}", hex(&v2.finalize())),
        untracked,
        submodules,
        flagged,
        resolved: None,
        changed,
        unread: None,
    })
}

/// The folder of `path` in the working tree `workdir`, for a read of what is on disk there.
fn on_disk(workdir: Option<&Path>, path: &BStr) -> Result<Option<std::path::PathBuf>, String> {
    let Some(workdir) = workdir else {
        return Ok(None);
    };
    let text = path.strip_suffix(b"/").unwrap_or(path).as_bstr();
    let relative = gix::path::from_bstr(text)
        .map_err(|_| format!("{path} is not a path this system can open"))?;
    Ok(Some(workdir.join(relative)))
}

/// The content of the untracked `path`, for version 3: an untracked repository's commit and its
/// own version 3 digest, a folder's entries one by one, or a file's or link's version as
/// [`working_version`] reads a tracked one. A path that cannot be read makes the tree unread.
fn untracked_content(
    workdir: Option<&Path>,
    path: &BStr,
    status: &PathStatus,
    file_mode: bool,
) -> Result<Vec<u8>, String> {
    let Some(full) = on_disk(workdir, path)? else {
        return Ok(b"absent".to_vec());
    };
    if status.untracked_repository {
        return repository_content(&full, path);
    }
    content_on_disk(&full, path, file_mode)
}

/// What is at a submodule's path now, for version 3, read without following a link (review round
/// 2 of #987): the submodule's own version 3 digest (what is checked out in it, its edits and its
/// untracked files by content) when a real folder holding a `.git` is there; a link's target or a
/// file's bytes when one is there instead; a real folder without `.git` by its files (review round
/// 3 of #987); `not checked out` when nothing is there. A folder on the way that is a link now
/// counts by that link's target, and is never followed.
///
/// Followed, a link back into the tree (`sub` linked to `.`, or a folder on the way linked to
/// `..`) opened the OUTER repository, whose status names the submodule again: a read with no end.
/// And a file put in a submodule's place was never read, so an edit to it was no change.
fn submodule_content(
    workdir: Option<&Path>,
    path: &BStr,
    file_mode: bool,
    commit: &gix::ObjectId,
) -> Result<Submodule, String> {
    let absent = || Submodule {
        content: b"not checked out".to_vec(),
        as_the_index_has_it: true,
    };
    let changed = |content: Vec<u8>| Submodule {
        content,
        as_the_index_has_it: false,
    };
    let (Some(workdir), Some(full)) = (workdir, on_disk(workdir, path)?) else {
        return Ok(absent());
    };
    match folders_on_the_way(workdir, &full, path)? {
        OnTheWay::Folders => {}
        OnTheWay::Missing => return Ok(absent()),
        OnTheWay::Link(link) => {
            let mut out = b"beyond a link ".to_vec();
            out.extend_from_slice(&content_on_disk(&link, path, file_mode)?);
            return Ok(changed(out));
        }
    }
    let unreadable = |e: std::io::Error| format!("{path} could not be read: {e}");
    let meta = match std::fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(absent()),
        Err(e) => return Err(unreadable(e)),
    };
    if !meta.is_dir() {
        // A link or a file in the submodule's place: its target or its bytes.
        let mut out = b"in its place ".to_vec();
        out.extend_from_slice(&content_on_disk(&full, path, file_mode)?);
        return Ok(changed(out));
    }
    if full.join(".git").exists() {
        let nested = repository_read(&full, path)?;
        let commit = commit.to_string();
        return Ok(Submodule {
            as_the_index_has_it: nested.clean && nested.commit.as_deref() == Some(&*commit),
            content: nested.content,
        });
    }
    // A real folder with no `.git`: its files, one by one. An empty one (`folder`) is what a clone
    // leaves for a submodule it did not fetch.
    let content = content_on_disk(&full, path, file_mode)?;
    Ok(Submodule {
        as_the_index_has_it: content == b"folder",
        content,
    })
}

/// What is on disk at the path of a tracked file the index marks assume-unchanged or
/// skip-worktree, for version 3 (#1131), read without following a link: absent (a sparse checkout
/// leaves a skip-worktree file off the disk), a link's target or a file's kind and bytes. A folder
/// on the way that is a link now counts by that link's target, and is never followed.
fn flagged_content(
    workdir: Option<&Path>,
    path: &BStr,
    file_mode: bool,
) -> Result<Vec<u8>, String> {
    let (Some(workdir), Some(full)) = (workdir, on_disk(workdir, path)?) else {
        return Ok(b"absent".to_vec());
    };
    match folders_on_the_way(workdir, &full, path)? {
        OnTheWay::Folders => content_on_disk(&full, path, file_mode),
        OnTheWay::Missing => Ok(b"absent".to_vec()),
        OnTheWay::Link(link) => {
            let mut out = b"beyond a link ".to_vec();
            out.extend_from_slice(&content_on_disk(&link, path, file_mode)?);
            Ok(out)
        }
    }
}

/// What is at a submodule's path, and whether it is what the index records: the commit it names
/// checked out with nothing changed, or no checkout at all. Anything else is named in the changed
/// paths, so a refusal can say where the tree changed.
struct Submodule {
    content: Vec<u8>,
    as_the_index_has_it: bool,
}

/// What lies between the working folder and a path in it.
enum OnTheWay {
    /// Every folder on the way is a real folder.
    Folders,
    /// A folder on the way is not there, or is a file: nothing is at the path.
    Missing,
    /// A folder on the way is a link now: the first such.
    Link(std::path::PathBuf),
}

/// The folders between `workdir` and `full` (its path `shown` in the tree), each read without
/// following a link.
fn folders_on_the_way(workdir: &Path, full: &Path, shown: &BStr) -> Result<OnTheWay, String> {
    let Ok(relative) = full.strip_prefix(workdir) else {
        return Err(format!("{shown} is not inside the working folder"));
    };
    let mut at = workdir.to_path_buf();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => return Ok(OnTheWay::Link(at)),
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Ok(OnTheWay::Missing),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(OnTheWay::Missing),
            Err(e) => return Err(format!("{shown} could not be read: {e}")),
        }
    }
    Ok(OnTheWay::Folders)
}

/// A repository inside the tree at `full` (`shown` is its path in the tree): its commit and its own
/// version 3 digest, or why it could not be read.
///
/// Opening a folder searches upward for a repository, and a `.git` that is not one (an empty `.git`
/// folder, a `.git` file naming a gitdir that is gone, as in a copied clone) is passed over: the
/// search would find the OUTER repository, whose status names `full` again, an endless recursion,
/// or record the outer repository's content for `full` (review round 1 of #987). So the repository
/// opened must have `full` as its own working folder; any other is refused, and the tree is unread.
fn repository_content(full: &Path, shown: &BStr) -> Result<Vec<u8>, String> {
    Ok(repository_read(full, shown)?.content)
}

/// [`repository_content`], with whether the repository is clean and at which commit.
fn repository_read(full: &Path, shown: &BStr) -> Result<Nested, String> {
    let unreadable = |why: String| format!("the repository at {shown} could not be read: {why}");
    // Never through a link (review round 2 of #987): a link back into the tree leads to the outer
    // repository, and the check below compares resolved folders, so it would pass.
    match std::fs::symlink_metadata(full) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            return Err(unreadable(
                "its path is a link or a file, not a folder of its own".to_string(),
            ))
        }
        Err(e) => return Err(unreadable(e.to_string())),
    }
    let repo = open_trusted(full).map_err(unreadable)?;
    let own = repo.workdir().and_then(|folder| folder.canonicalize().ok());
    if own.is_none() || own != full.canonicalize().ok() {
        return Err(unreadable(
            "its .git is not a repository of its own (an empty .git folder, or a .git file naming \
             a git folder that is not there)"
                .to_string(),
        ));
    }
    let nested = read(&repo).map_err(unreadable)?;
    let mut content = b"repository ".to_vec();
    content.extend_from_slice(nested.commit.as_deref().unwrap_or_default().as_bytes());
    content.push(b' ');
    content.extend_from_slice(nested.digest.as_bytes());
    Ok(Nested {
        commit: nested.commit,
        clean: nested.clean,
        content,
    })
}

/// A repository inside the tree, as [`repository_read`] read it.
struct Nested {
    /// The commit checked out in it.
    commit: Option<String>,
    /// Nothing in it differs from that commit, its own submodules included.
    clean: bool,
    /// Its commit and its own version 3 digest.
    content: Vec<u8>,
}

/// What is on disk at `full` (`shown` is its path in the tree): absent, a link's target, a file's
/// kind and bytes, or a folder's entries in name order, each with its own content (a repository
/// among them by [`repository_content`]). A link is never followed.
pub(super) fn content_on_disk(
    full: &Path,
    shown: &BStr,
    file_mode: bool,
) -> Result<Vec<u8>, String> {
    let unreadable = |e: std::io::Error| format!("{shown} could not be read: {e}");
    let meta = match std::fs::symlink_metadata(full) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(b"absent".to_vec()),
        Err(e) => return Err(unreadable(e)),
    };
    if !meta.is_dir() {
        return file_version(full, &meta, file_mode).map_err(unreadable);
    }
    if full.join(".git").exists() {
        return repository_content(full, shown);
    }
    let mut names: Vec<std::ffi::OsString> = std::fs::read_dir(full)
        .map_err(unreadable)?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<Result<_, _>>()
        .map_err(unreadable)?;
    names.sort();
    let mut out = b"folder".to_vec();
    for name in names {
        let mut inner: BString = shown.to_owned();
        inner.push(b'/');
        inner.extend_from_slice(name.as_encoded_bytes());
        out.push(0);
        out.extend_from_slice(name.as_encoded_bytes());
        out.push(0);
        out.extend_from_slice(&Sha256::digest(content_on_disk(
            &full.join(&name),
            inner.as_bstr(),
            file_mode,
        )?));
    }
    Ok(out)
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
    let Some(full) = on_disk(workdir, path)? else {
        return Ok(b"absent".to_vec());
    };
    let unreadable = |e: std::io::Error| format!("{path} could not be read: {e}");
    let meta = match std::fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(b"absent".to_vec()),
        Err(e) => return Err(unreadable(e)),
    };
    file_version(&full, &meta, file_mode).map_err(unreadable)
}

/// The version of the file, link or other entry at `full` whose metadata is `meta`: a link's
/// target, a file's kind (with its executable bit when `file_mode`) and a hash of its bytes, read
/// as a stream, or `other`.
fn file_version(
    full: &Path,
    meta: &std::fs::Metadata,
    file_mode: bool,
) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(full)?;
        out.extend_from_slice(b"link ");
        out.extend_from_slice(&Sha256::digest(target.as_os_str().as_encoded_bytes()));
    } else if meta.is_file() {
        let executable = file_mode && is_executable(meta);
        out.extend_from_slice(if executable { b"exec " } else { b"file " });
        let mut hasher = Sha256::new();
        std::io::copy(&mut std::fs::File::open(full)?, &mut hasher)?;
        out.extend_from_slice(&hasher.finalize());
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
