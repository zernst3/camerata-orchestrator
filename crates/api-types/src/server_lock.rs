//! One server for each data folder.
//!
//! The server takes an exclusive lock on [`path`] before it reads or writes a store and holds it for
//! as long as it runs. The operating system lets go of it when the process ends, however it ends, so
//! a lock never outlives its server. Of two servers started on one folder at the same moment, the
//! second ends with [`ALREADY_RUNNING_EXIT`] and has touched nothing.
//!
//! The file says which server holds it and which app started it ([`Holder`]). When the server is gone,
//! another copy of the app reads there whose job it is to start the next one.

use std::fs::{File, TryLockError};
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The app tells the server it starts its own process id in this variable.
pub const APP_PID_ENV: &str = "CAMERATA_APP_PID";

/// How a server ends that found another one on its data folder.
pub const ALREADY_RUNNING_EXIT: i32 = 75;

/// What a server writes into its lock. It stays there when the server is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    /// The process id of the app that started it. `None`: a person did.
    pub app: Option<u32>,
    /// Its own process id.
    pub server: u32,
    /// The commit it was built from, as `/api/health` reports it.
    pub commit: Option<String>,
    /// Its state folder, as `/api/health` reports it.
    pub state_dir: Option<String>,
}

/// The lock of this process's data folder. `None` when there is no data folder.
pub fn path() -> Option<PathBuf> {
    crate::data_dir::camerata_dir().map(|dir| dir.join("server.lock"))
}

/// Take the lock for the server `holder`; it is held until the file is dropped. `Ok(None)` when
/// another server holds it.
pub fn take(path: &Path, holder: &Holder) -> std::io::Result<Option<File>> {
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
    file.write_all(&serde_json::to_vec(holder)?)?;
    Ok(Some(file))
}

/// The last server on this data folder, running or not. `None` when nobody knows.
pub fn holder(path: &Path) -> Option<Holder> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// The app that started the last server on this data folder. `None`: a person did, or nobody knows.
pub fn started_by(path: &Path) -> Option<u32> {
    holder(path)?.app
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_at_a_time_and_the_file_says_who_started_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("camerata").join("server.lock");
        assert_eq!(started_by(&path), None, "no server yet");
        let server = |app| Holder {
            app,
            server: 7,
            commit: Some("one".to_string()),
            state_dir: None,
        };

        let first = take(&path, &server(Some(4321)))
            .unwrap()
            .expect("nobody holds it");
        assert!(take(&path, &server(Some(99))).unwrap().is_none(), "held");
        assert_eq!(holder(&path), Some(server(Some(4321))));
        assert_eq!(started_by(&path), Some(4321), "the second left no trace");

        drop(first);
        assert_eq!(started_by(&path), Some(4321), "still known afterwards");
        let _second = take(&path, &server(None)).unwrap().expect("free again");
        assert_eq!(started_by(&path), None, "a person started this one");
    }
}
