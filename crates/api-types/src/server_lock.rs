//! One server for each data folder.
//!
//! The server takes an exclusive lock on [`path`] before it reads or writes a store and holds it for
//! as long as it runs. The operating system lets go of it when the process ends, however it ends, so
//! a lock never outlives its server. Of two servers started on one folder at the same moment, the
//! second ends with [`ALREADY_RUNNING_EXIT`] and has touched nothing.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

/// How a server ends that found another one on its data folder.
pub const ALREADY_RUNNING_EXIT: i32 = 75;

/// The lock of this process's data folder. `None` when there is no data folder.
pub fn path() -> Option<PathBuf> {
    crate::data_dir::camerata_dir().map(|dir| dir.join("server.lock"))
}

/// Take the lock; it is held until the file is dropped. `Ok(None)` when another server holds it.
pub fn take(path: &Path) -> std::io::Result<Option<File>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("camerata").join("server.lock");
        let first = take(&path).unwrap().expect("nobody holds it");
        assert!(take(&path).unwrap().is_none(), "held");
        drop(first);
        assert!(take(&path).unwrap().is_some(), "free again");
    }
}
