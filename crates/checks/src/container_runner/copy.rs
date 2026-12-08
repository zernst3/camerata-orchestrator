//! The copy of the worktree a container runs on.
//!
//! The container never mounts the worktree itself: a client's install or test step could write
//! anywhere it is given, and the worktree is what the run commits. It gets a copy in a temporary
//! folder that is removed when the copy is dropped.
//!
//! What stays out: version control data and what the host built or installed
//! ([`SKIPPED_DIRS`]): the container installs and builds for itself, and host-built packages
//! (native modules, virtual environments) are for the wrong machine. Files whose name marks them
//! as secret ([`is_secret_file_name`]: `.env`, keys, credentials) stay out as well: the install
//! step has network, and a client's install script could send them out.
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
    secrets_left_out: usize,
}

impl WorktreeCopy {
    /// The copy's folder (absolute).
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// How many files were left out because their name marks them as secret
    /// ([`is_secret_file_name`]).
    pub fn secret_files_left_out(&self) -> usize {
        self.secrets_left_out
    }

    /// Delete the copy and say whether that worked (dropping it deletes it too, but silently).
    pub fn close(self) -> io::Result<()> {
        self.dir.close()
    }

    /// [`WorktreeCopy::close`] on the blocking thread pool: deleting an installed dependency tree
    /// can take seconds, which must not stall the runtime's worker threads.
    pub async fn close_async(self) -> io::Result<()> {
        tokio::task::spawn_blocking(move || self.close())
            .await
            .map_err(io::Error::other)?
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
    let mut counts = Counts::default();
    copy_dir(worktree, dir.path(), &mut counts)?;
    fs::write(
        dir.path().join(COPY_MARKER),
        "camerata container check copy\n",
    )?;
    Ok(WorktreeCopy {
        dir,
        files: counts.files,
        secrets_left_out: counts.secrets_left_out,
    })
}

/// [`copy_worktree`] on the blocking thread pool, so a large worktree does not stall the
/// runtime's worker threads.
pub async fn copy_worktree_async(worktree: PathBuf) -> io::Result<WorktreeCopy> {
    tokio::task::spawn_blocking(move || copy_worktree(&worktree))
        .await
        .map_err(io::Error::other)?
}

/// What a copy copied and what it left out.
#[derive(Default)]
struct Counts {
    files: usize,
    secrets_left_out: usize,
}

/// Whether a file's name marks it as one that may hold a secret: `.env` and `.env.*`, key and
/// certificate files (`.pem`, `.key`, `.p12`, `.pfx`), `id_rsa`, `credentials` and any name with
/// `secret` in it, in any letter case. The same list keeps such files out of every model prompt
/// (`is_secret_file` in `crates/server/src/grounding.rs`); the install step has network, so a
/// secret in the copy could leave the machine.
pub fn is_secret_file_name(name: &str) -> bool {
    let base = name.to_ascii_lowercase();
    base == ".env"
        || base.starts_with(".env.")
        || base.ends_with(".pem")
        || base.ends_with(".key")
        || base.ends_with(".p12")
        || base.ends_with(".pfx")
        || base == "id_rsa"
        || base == "credentials"
        || base.contains("secret")
}

/// Copy the entries of `from` into the existing folder `to`.
fn copy_dir(from: &Path, to: &Path, counts: &mut Counts) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_str();
        // In a linked worktree `.git` is a FILE naming the main checkout's path: it stays out too.
        if name == Some(".git") {
            continue;
        }
        let target = to.join(&file_name);
        // `file_type` does not follow links.
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&source, &target)?;
        } else if kind.is_dir() {
            let skipped = name.is_some_and(|name| SKIPPED_DIRS.contains(&name));
            if !skipped {
                fs::create_dir(&target)?;
                copy_dir(&source, &target, counts)?;
            }
        } else if kind.is_file() {
            if name.is_none_or(is_secret_file_name) {
                // A name that is not valid text cannot be checked, so it stays out as well.
                counts.secrets_left_out += 1;
                continue;
            }
            fs::copy(&source, &target)?;
            counts.files += 1;
        }
    }
    Ok(())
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
