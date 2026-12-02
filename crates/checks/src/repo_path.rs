//! Making a repository path safe to hand to gitoxide (#587). gitoxide reads the process's
//! current folder on every open and discovery, and fails with "Could not obtain the current
//! working directory" when that folder has been removed, which the system git never noticed. A
//! server started from a folder that is later deleted would then fail to read any repository.

use std::path::{Path, PathBuf};

/// `dir` as an absolute path that gitoxide can open, whatever the process's current folder.
///
/// - A relative `dir` is made absolute against the current folder, once. `Err` (naming the
///   path) when that folder is gone, since the path cannot be placed.
/// - An absolute `dir` does not depend on the current folder: see [`keep_a_current_folder`].
///
/// Every gitoxide entry point (open, discover, init, clone) goes through this, because each one
/// reads the process's current folder.
pub fn absolute_for_gix(dir: &Path) -> Result<PathBuf, String> {
    if dir.is_absolute() {
        keep_a_current_folder()?;
        return Ok(dir.to_path_buf());
    }
    match std::env::current_dir() {
        Ok(cwd) => Ok(cwd.join(dir)),
        Err(why) => Err(format!(
            "{} is a relative path and the current folder is gone ({why})",
            dir.display()
        )),
    }
}

/// Make sure the process has a current folder, for a gitoxide call whose paths are all absolute.
/// Only when the current folder no longer exists (`NotFound`) the process moves to the system
/// temporary folder (or `/`), and a warning names it, because a relative read made afterwards
/// resolves there. Any other failure to read the current folder (an unreadable parent, say) is
/// returned: the folder still resolves relative paths, so it is not moved.
pub fn keep_a_current_folder() -> Result<(), String> {
    match std::env::current_dir() {
        Ok(_) => Ok(()),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => {
            let temp = std::env::temp_dir();
            let moved = std::env::set_current_dir(&temp)
                .map(|()| temp.clone())
                .or_else(|_| std::env::set_current_dir("/").map(|()| PathBuf::from("/")));
            match moved {
                Ok(to) => {
                    tracing::warn!(
                        folder = %to.display(),
                        "the process's current folder was removed; moved to this folder so \
                         repositories can be opened (relative paths now resolve here)"
                    );
                    Ok(())
                }
                Err(e) => Err(format!(
                    "the current folder is gone and no other folder could be entered ({e})"
                )),
            }
        }
        Err(why) => Err(format!("the current folder could not be read ({why})")),
    }
}
