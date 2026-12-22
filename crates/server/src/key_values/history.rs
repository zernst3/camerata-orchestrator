//! A saved inspection's commit, read from git objects (#1005), for a repository whose folder no
//! longer stands at that commit or has uncommitted changes.
//!
//! The files of the commit are written into a private copy ([`Mirror`], the scan's own, so it is
//! removed on every exit, swept at the next start and found by "Delete source"), and the key-value
//! check reads that copy with the walk it reads a folder with. Objects are read in process through
//! gitoxide: nothing is checked out, the repository's folder is not touched and no program the
//! repository names is run.
//!
//! No file takes more memory than the largest any reader of a run opens
//! ([`MAX_COPIED_BYTES`]). A larger one is checked by its name in the folder, so its copy has its
//! size and none of its content.
//!
//! A folder can hold what history does not: a submodule's files, a file stored with Git LFS, a
//! file a filter rewrites on the way out (an encrypted one). The record would then miss what the
//! inspection read, so each of them refuses ([`Unread::NotHeld`]) instead.

use std::io::Write;
use std::path::Path;

use gix::objs::tree::EntryKind;

use crate::client_source::git::{commit_of, is_full_sha, open_trusted};
use crate::onboard::files::TrackedPaths;
use crate::scan_mirror::Mirror;

/// Why a commit was not copied.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unread {
    /// The commit, or a part of it, is not in the repository: a rewritten history or a shallow
    /// clone.
    Gone,
    /// The commit does not hold what the folder held. Says what.
    NotHeld(&'static str),
    /// It could not be read. Says why.
    Failed(String),
}

/// The files of one commit in a private copy, removed when this is dropped.
#[derive(Debug)]
pub(super) struct CommitCopy {
    mirror: Mirror,
    tracked: TrackedPaths,
}

impl CommitCopy {
    /// The copy's folder, which holds what the repository's folder held.
    pub(super) fn root(&self) -> &Path {
        self.mirror.path()
    }

    /// The commit's files, as the index of a clean checkout of it would list them.
    pub(super) fn take_tracked(&mut self) -> TrackedPaths {
        std::mem::take(&mut self.tracked)
    }
}

/// The largest file whose content is copied: the walk opens none above it.
const MAX_COPIED_BYTES: u64 = crate::onboard::files::MAX_DISK_TOML_CHECK_BYTES;

const SUBMODULE: &str = "it holds a git submodule, whose files its history does not hold";
const LFS: &str = "it holds a file stored with Git LFS, whose content its history does not hold";
const FILTERED: &str = "it holds files a git filter rewrites (an encrypted file, say), which its \
                        history does not hold as the inspection read them";

/// Copy the files of commit `sha` under the folder `dir` (the repository's folder, or a folder
/// inside it) into a private copy. Blocking.
pub(super) fn copy_commit(dir: &Path, sha: &str, label: &str) -> Result<CommitCopy, Unread> {
    let repo = open_trusted(dir).map_err(Unread::Failed)?;
    if !is_full_sha(sha) {
        return Err(Unread::Failed(
            "its saved commit id is not one git can read".to_string(),
        ));
    }
    let id = gix::ObjectId::from_hex(sha.as_bytes()).map_err(|e| Unread::Failed(e.to_string()))?;
    let commit = commit_of(&repo, id).ok_or(Unread::Gone)?;
    let top = repo
        .find_commit(commit)
        .and_then(|c| c.tree())
        .map_err(|_| Unread::Gone)?;
    let tree = subfolder_tree(&repo, top.id, dir)?;
    if filters_in(&repo.common_dir().join("info").join("attributes")) {
        return Err(Unread::NotHeld(FILTERED));
    }

    // Every file of the commit, and its size, before anything is written.
    let mut files: Vec<(Vec<u8>, gix::ObjectId, u64)> = Vec::new();
    let mut bytes = 0u64;
    let mut folders = vec![(tree, Vec::<u8>::new())];
    while let Some((tree, prefix)) = folders.pop() {
        let tree = repo.find_tree(tree).map_err(|_| Unread::Gone)?;
        for entry in tree.iter() {
            let entry = entry.map_err(|e| Unread::Failed(e.to_string()))?;
            let name: &[u8] = entry.filename();
            if !is_plain_name(name) {
                return Err(Unread::Failed(
                    "the commit holds a file name that would be written outside its folder"
                        .to_string(),
                ));
            }
            let mut path = prefix.clone();
            if !path.is_empty() {
                path.push(b'/');
            }
            path.extend_from_slice(name);
            match entry.mode().kind() {
                EntryKind::Tree => folders.push((entry.oid().to_owned(), path)),
                EntryKind::Blob | EntryKind::BlobExecutable => {
                    let header = repo.find_header(entry.oid()).map_err(|_| Unread::Gone)?;
                    let size = header.size();
                    if size <= MAX_COPIED_BYTES {
                        bytes = bytes.saturating_add(size);
                    }
                    files.push((path, entry.oid().to_owned(), size));
                }
                // Never followed: the walk names a link as not read, so it records nothing.
                EntryKind::Link => {}
                EntryKind::Commit => return Err(Unread::NotHeld(SUBMODULE)),
            }
        }
    }
    // The order of the index, which the walk reads the files its ignore rules skip in.
    files.sort();

    let mirror = Mirror::empty_for(dir, label, bytes).map_err(|e| Unread::Failed(e.to_string()))?;
    let mut tracked = TrackedPaths::default();
    for (path, oid, size) in &files {
        let shown = match std::str::from_utf8(path) {
            Ok(text) => {
                tracked.text.push(text.to_string());
                text.to_string()
            }
            Err(_) => {
                let shown = crate::onboard::files::display_non_utf8_path(path);
                tracked.not_utf8.push(shown.clone());
                shown
            }
        };
        let attributes = shown == ".gitattributes" || shown.ends_with("/.gitattributes");
        if *size > MAX_COPIED_BYTES {
            // Its filters cannot be told, so it may hide what the folder held.
            if attributes {
                return Err(Unread::NotHeld(FILTERED));
            }
            write_new(mirror.path(), path, |file| file.set_len(*size))?;
            continue;
        }
        let blob = repo.find_blob(*oid).map_err(|_| Unread::Gone)?;
        let data: &[u8] = &blob.data;
        if data.starts_with(b"\0GITCRYPT\0") {
            return Err(Unread::NotHeld(FILTERED));
        }
        if data.starts_with(b"version https://git-lfs.github.com/spec/")
            && !crate::onboard::files::is_binary_type(&shown)
        {
            return Err(Unread::NotHeld(LFS));
        }
        if attributes && names_a_filter(data) {
            return Err(Unread::NotHeld(FILTERED));
        }
        write_new(mirror.path(), path, |file| file.write_all(data))?;
    }
    Ok(CommitCopy { mirror, tracked })
}

/// The tree of the folder `dir` inside the commit whose top tree is `top`.
fn subfolder_tree(
    repo: &gix::Repository,
    top: gix::ObjectId,
    dir: &Path,
) -> Result<gix::ObjectId, Unread> {
    let read = |path: &Path| {
        path.canonicalize()
            .map_err(|e| Unread::Failed(format!("its folder could not be read ({e})")))
    };
    let workdir = read(
        repo.workdir()
            .ok_or_else(|| Unread::Failed("the repository has no working tree".to_string()))?,
    )?;
    let folder = read(dir)?;
    let prefix = folder.strip_prefix(&workdir).map_err(|_| {
        Unread::Failed("its folder is not inside the repository's working tree".to_string())
    })?;
    let mut tree = top;
    for part in prefix.components() {
        let name = part.as_os_str().to_string_lossy().into_owned();
        let found = repo.find_tree(tree).map_err(|_| Unread::Gone)?;
        let next = found
            .iter()
            .filter_map(Result::ok)
            .find(|e| e.filename() == name.as_bytes() && e.mode().is_tree())
            .map(|e| e.oid().to_owned());
        tree =
            next.ok_or_else(|| Unread::Failed("the commit does not hold its folder".to_string()))?;
    }
    Ok(tree)
}

/// A tree entry's name that stays inside the folder it is written in.
fn is_plain_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name != b"."
        && name != b".."
        && !name.eq_ignore_ascii_case(b".git")
        && !name.iter().any(|b| matches!(b, b'/' | b'\\' | 0))
}

/// Whether an attributes file gives any path a filter other than Git LFS, whose files are told
/// apart by their content.
fn names_a_filter(attributes: &[u8]) -> bool {
    String::from_utf8_lossy(attributes)
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .flat_map(|line| line.split_whitespace().skip(1))
        .any(|a| a.starts_with("filter=") && a != "filter=lfs")
}

/// [`names_a_filter`] of the file at `path`; false when there is none.
fn filters_in(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|text| names_a_filter(&text))
}

/// Write the file at `path` under `root` with `fill`, never over a file already written: on a file system that
/// does not tell names apart by case, the second of two such files would replace the first.
fn write_new(
    root: &Path,
    path: &[u8],
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<(), Unread> {
    #[cfg(unix)]
    let rel = {
        use std::os::unix::ffi::OsStrExt;
        std::path::PathBuf::from(std::ffi::OsStr::from_bytes(path))
    };
    #[cfg(not(unix))]
    let rel = std::path::PathBuf::from(std::str::from_utf8(path).map_err(|_| {
        Unread::Failed("it holds a file name this machine cannot write".to_string())
    })?);
    let full = root.join(rel);
    let written = full
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&full)
        })
        .and_then(|mut file| fill(&mut file));
    written.map_err(|e| {
        Unread::Failed(format!(
            "a file of the commit could not be copied for reading ({e})"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_leaves_its_folder_is_not_plain() {
        for name in [
            &b""[..],
            b".",
            b"..",
            b".git",
            b".GIT",
            b"a/b",
            b"a\\b",
            b"a\0b",
        ] {
            assert!(!is_plain_name(name), "{name:?}");
        }
        for name in [&b"a"[..], b".env", b".gitignore", b"..a", b"caf\xe9"] {
            assert!(is_plain_name(name), "{name:?}");
        }
    }

    #[test]
    fn only_a_filter_other_than_lfs_counts() {
        assert!(names_a_filter(b"*.env filter=git-crypt diff=git-crypt\n"));
        assert!(!names_a_filter(
            b"*.psd filter=lfs diff=lfs merge=lfs -text\n"
        ));
        assert!(!names_a_filter(
            b"# *.env filter=git-crypt\n*.txt text eol=lf\n"
        ));
    }
}
