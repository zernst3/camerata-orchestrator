//! Making a repository path safe to hand to gitoxide (#587). gitoxide reads the process's
//! current folder on every open and discovery, and fails with "Could not obtain the current
//! working directory" when that folder has been removed, which the system git never noticed. A
//! server started from a folder that is later deleted would then fail to read any repository.

use std::path::{Path, PathBuf};

/// `dir` as an absolute path that gitoxide can open, whatever the process's current folder.
///
/// - A relative `dir` is made absolute against the current folder, once. `Err` (naming the
///   path) when that folder is gone, since the path cannot be placed.
/// - An absolute `dir` does not depend on the current folder. If the current folder is gone,
///   the process moves to the system temporary folder (it had no usable folder to lose, and
///   every later relative read would already have failed), so gitoxide can open the path.
pub fn absolute_for_gix(dir: &Path) -> Result<PathBuf, String> {
    if dir.is_absolute() {
        if std::env::current_dir().is_err() {
            // Best effort: gitoxide reports its own error if neither folder can be entered.
            let _ = std::env::set_current_dir(std::env::temp_dir())
                .or_else(|_| std::env::set_current_dir("/"));
        }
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
