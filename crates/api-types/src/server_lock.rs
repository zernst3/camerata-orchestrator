//! One server for each data folder.
//!
//! The server takes an exclusive lock on [`path`] before it reads or writes a store and holds it for
//! as long as it runs. The operating system lets go of it when the process ends, however it ends, so
//! a lock never outlives its server. Of two servers started on one folder at the same moment, the
//! second ends with [`ALREADY_RUNNING_EXIT`] and has touched nothing.
//!
//! The file says which app started the server. When the server is gone, another copy of the app reads
//! there whose job it is to start the next one.

use std::fs::{File, TryLockError};
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};

/// The app tells the server it starts its own process id in this variable.
pub const APP_PID_ENV: &str = "CAMERATA_APP_PID";

/// How a server ends that found another one on its data folder.
pub const ALREADY_RUNNING_EXIT: i32 = 75;

/// The lock of this process's data folder. `None` when there is no data folder.
pub fn path() -> Option<PathBuf> {
    crate::data_dir::camerata_dir().map(|dir| dir.join("server.lock"))
}

/// Take the lock for a server that `app` started (`None`: a person did); it is held until the file
/// is dropped. `Ok(None)` when another server holds it.
pub fn take(path: &Path, app: Option<u32>) -> std::io::Result<Option<File>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(e)) => return Err(e),
    }
    file.set_len(0)?;
    file.rewind()?;
    if let Some(pid) = app {
        write!(file, "{pid}")?;
    }
    Ok(Some(file))
}

/// The app that started the last server on this data folder. `None`: a person did, or nobody knows.
pub fn started_by(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_at_a_time_and_the_file_says_who_started_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("camerata").join("server.lock");
        assert_eq!(started_by(&path), None, "no server yet");

        let first = take(&path, Some(4321)).unwrap().expect("nobody holds it");
        assert!(take(&path, Some(99)).unwrap().is_none(), "held");
        assert_eq!(started_by(&path), Some(4321), "the second left no trace");

        drop(first);
        assert_eq!(started_by(&path), Some(4321), "still known afterwards");
        let _second = take(&path, None).unwrap().expect("free again");
        assert_eq!(started_by(&path), None, "a person started this one");
    }
}
