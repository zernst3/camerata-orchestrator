//! The copy of the worktree a container runs on.
//!
//! The container never mounts the worktree itself: a client's install or test step could write
//! anywhere it is given, and the worktree is what the run commits. It gets a copy in a temporary
//! folder that is removed when the copy is dropped.
//!
//! What stays out: version control data and what the host built or installed
//! ([`SKIPPED_DIRS`]): the container installs and builds for itself, and host-built packages
//! (native modules, virtual environments) are for the wrong machine.
//!
//! Links are copied as links and never followed. A link that points outside the worktree (to a
//! key in the home folder, say) would otherwise copy that file into the container. Inside the
//! container a link resolves against the container's own filesystem, so it reaches nothing on
//! the host. Other special files (sockets, pipes) are left out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The file the copy carries so the container can tell it is looking at the copy and not at an
/// empty folder an engine mounted in its place (see [`super::command::shell_script`]).
pub const COPY_MARKER: &str = ".camerata-copy-check";

/// Folders never copied, at any depth: version control data, and what the host built or
/// installed. A FILE with one of these names is copied.
pub const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".venv",
    "__pycache__",
    ".camerata-shared-target",
    ".camerata-worktrees",
];

/// The temporary copy of a worktree. The folder is removed when this is dropped.
#[derive(Debug)]
pub struct WorktreeCopy {
    dir: tempfile::TempDir,
    files: usize,
}

impl WorktreeCopy {
    /// The copy's folder (absolute).
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// How many regular files were copied (the marker not counted).
    pub fn files(&self) -> usize {
        self.files
    }
}

/// Copy `worktree` into a new temporary folder. Blocking: call [`copy_worktree_async`] from
/// async code.
pub fn copy_worktree(worktree: &Path) -> io::Result<WorktreeCopy> {
    let meta = fs::metadata(worktree)?;
    if !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a folder", worktree.display()),
        ));
    }
    let dir = tempfile::Builder::new()
        .prefix("camerata-container-check-")
        .tempdir()?;
    let files = copy_dir(worktree, dir.path())?;
    fs::write(
        dir.path().join(COPY_MARKER),
        "camerata container check copy\n",
    )?;
    Ok(WorktreeCopy { dir, files })
}

/// [`copy_worktree`] on the blocking thread pool, so a large worktree does not stall the
/// runtime's worker threads.
pub async fn copy_worktree_async(worktree: PathBuf) -> io::Result<WorktreeCopy> {
    tokio::task::spawn_blocking(move || copy_worktree(&worktree))
        .await
        .map_err(io::Error::other)?
}

/// Copy the entries of `from` into the existing folder `to`. Returns the regular files copied.
fn copy_dir(from: &Path, to: &Path) -> io::Result<usize> {
    let mut files = 0;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        // `file_type` does not follow links.
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&source, &target)?;
        } else if kind.is_dir() {
            let skipped = entry
                .file_name()
                .to_str()
                .is_some_and(|name| SKIPPED_DIRS.contains(&name));
            if !skipped {
                fs::create_dir(&target)?;
                files += copy_dir(&source, &target)?;
            }
        } else if kind.is_file() {
            fs::copy(&source, &target)?;
            files += 1;
        }
    }
    Ok(files)
}

/// Recreate the link at `source` as a link at `target`, pointing where it points. Never read
/// through.
#[cfg(unix)]
fn copy_link(source: &Path, target: &Path) -> io::Result<()> {
    let points_to = fs::read_link(source)?;
    std::os::unix::fs::symlink(points_to, target)
}

/// On a platform with no portable link call, a link is left out (never followed).
#[cfg(not(unix))]
fn copy_link(_source: &Path, _target: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
