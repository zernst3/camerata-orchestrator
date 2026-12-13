//! One lock per session list (#940), taken by every writer and by every deletion of the list.
//!
//! A list has live writers (a project's chat, its development console steps, a recheck of a run)
//! that a deletion does not stop. Without a lock a deletion re-reads the list and then removes it,
//! and a write can land in between: the id is appended to a list about to go, or to a file
//! already unlinked, and is lost while its session file remains. With the lock a write and a
//! deletion never interleave: a write either lands before the deletion's re-read (the deletion
//! sees the id and keeps the list) or after the deletion is done (the write starts a new list).
//!
//! The lock is the operating system's exclusive advisory lock on `<list>.lock` (the same kind as a
//! run's `lock.json`): held for as long as the [`ListLock`] lives, released by the kernel when the
//! process ends however it ends, and shared by every process on the machine (the app, `camerata
//! inspect`, a recheck). The lock file holds nothing. A deletion that removes the list removes the
//! lock file too, while it holds it, so nothing of a deleted list is left; a taker that was waiting
//! on the removed file finds its path gone or pointing at a new file and takes the lock again.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

/// How many times a taker follows a lock file that was removed under it before it gives up. Each
/// retry means a deletion removed the list meanwhile, so this is never reached in practice; it only
/// keeps a broken filesystem from looping forever.
const MAX_RETAKES: usize = 64;

/// The lock file of the list at `list`: `<list>.lock`, beside it.
pub fn list_lock_path(list: &Path) -> PathBuf {
    let mut name = list.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    list.with_file_name(name)
}

/// Who takes a list's lock: the order of events differs only in what a test may observe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListRole {
    /// A model call putting its session on the list ([`super::SessionSink::try_record`]).
    Writer,
    /// A deletion that re-reads the list and removes it.
    Delete,
}

/// A point of the list's protocol a test may step in at ([`hooks`]). Outside tests every point is
/// an empty call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListPoint {
    /// The lock is held by someone else and this taker is about to wait for it.
    Waiting(ListRole),
    /// A writer holds the lock and has the list open, and is about to append its line.
    Appending,
    /// A deletion holds the lock, has re-read the list and is about to remove it.
    Removing,
    /// A model call whose session is on the list has ended (its process is gone) and is about to
    /// let go of its place among the calls in flight.
    CallEnded,
}

/// The file that marks the model calls of the list at `list` still running: `<list>.calls`,
/// beside it.
pub fn calls_lock_path(list: &Path) -> PathBuf {
    let mut name = list.file_name().unwrap_or_default().to_os_string();
    name.push(".calls");
    list.with_file_name(name)
}

/// Whether a model call of the list at `list` is in flight right now (#1042): a look before a
/// delete removes anything, so a delete that would be refused changes nothing. Creates nothing: a
/// list that never had a call has no calls file. The answer is only as old as the look; the
/// deletion's own take of the calls ([`DeleteLocks::take`]) is the one that decides.
pub fn calls_in_flight(list: &Path) -> std::io::Result<bool> {
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .open(calls_lock_path(list))
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            Ok(false)
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// One model call of a list, in flight while this value lives (#1000): a shared lock on
/// [`calls_lock_path`], taken before the call's session is put on the list and let go only once
/// the call's `claude` process is gone. Its session file is written for as long as the process
/// runs, after its id is on the list; a deletion waits for every call in flight ([`DeleteLocks`])
/// before it re-reads and removes the list, so it never removes the list a running call's file
/// still needs. Calls do not wait for each other: many hold the shared lock at once.
#[derive(Debug)]
pub struct CallInFlight {
    held: Option<(File, PathBuf)>,
}

impl CallInFlight {
    /// A call whose sink keeps no list on disk: nothing to mark.
    pub(super) fn none() -> Self {
        Self { held: None }
    }
}

impl Drop for CallInFlight {
    fn drop(&mut self) {
        if let Some((file, list)) = &self.held {
            hooks::fire(list, ListPoint::CallEnded);
            // Closing the file releases the lock too; unlocking first says so plainly.
            let _ = file.unlock();
        }
    }
}

/// The lock on one session list, held while this value lives.
#[derive(Debug)]
pub struct ListLock {
    file: File,
    path: PathBuf,
    list: PathBuf,
}

impl ListLock {
    /// Take the lock of the list at `list` for a write, creating the list's folder when it does
    /// not exist (the write creates the list there next). Waits while another writer or a
    /// deletion holds it.
    pub fn for_writer(list: &Path) -> std::io::Result<Self> {
        if let Some(dir) = list.parent() {
            std::fs::create_dir_all(dir)?;
        }
        take(list, ListRole::Writer)
    }

    /// Take the lock of the list at `list` for a write, in a folder that must already exist: a
    /// run's list, whose folder only the run creates (#940 round 1). When the folder is gone (a
    /// delete removed the run, before or while this taker waited), opening the lock file fails and
    /// the write is refused; the folder is never brought back holding a list no delete would read.
    pub fn for_writer_in_existing_folder(list: &Path) -> std::io::Result<Self> {
        take(list, ListRole::Writer)
    }

    /// Take the lock of the list at `list` for a deletion. `None` when the list's folder does not
    /// exist: there is no list to remove and nothing is created. Waits while a writer holds it.
    pub fn for_delete(list: &Path) -> std::io::Result<Option<Self>> {
        match list.parent() {
            Some(dir) if !dir.as_os_str().is_empty() && !dir.is_dir() => return Ok(None),
            _ => {}
        }
        match take(list, ListRole::Delete) {
            Ok(lock) => Ok(Some(lock)),
            // The folder went between the look and the open: nothing to remove.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Mark a model call of this list in flight ([`CallInFlight`]), while this lock is held. Never
    /// waits: the calls are held exclusively only for the instant a deletion takes them, which it
    /// does while holding this lock ([`DeleteLocks::take`]) or when it looks before removing
    /// anything ([`calls_in_flight`]); a call that meets that is refused (`WouldBlock`) and can be
    /// made again once the deletion is over.
    pub fn start_call(&self) -> std::io::Result<CallInFlight> {
        let file = open_lock_file(&calls_lock_path(&self.list))?;
        match file.try_lock_shared() {
            Ok(()) => Ok(CallInFlight {
                held: Some((file, self.list.clone())),
            }),
            Err(std::fs::TryLockError::WouldBlock) => Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "the list is being deleted right now",
            )),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }

    /// Remove the lock file while it is held, once the list itself is gone, so nothing of the list
    /// is left. A taker waiting on it takes the lock again on a new file. A lock file already gone
    /// (its folder was removed with the list) is fine.
    pub fn remove_file(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// What a deletion of a list holds while it re-reads and removes it (#940, #1000): the list's lock,
/// and the calls of the list held exclusively, so no model call of the list is in flight.
#[derive(Debug)]
pub struct DeleteLocks {
    list: ListLock,
    calls: File,
    calls_path: PathBuf,
}

/// What a deletion answers when it meets a model call in flight on its list (#1042), word for
/// word. The caller shows it as it is.
pub const CALLS_RUNNING_REFUSAL: &str =
    "Not deleted: a model call is using this list right now. Delete again when it has finished.";

impl DeleteLocks {
    /// Take the list's lock for a deletion and the calls of the list exclusively. `None` when the
    /// list's folder does not exist: there is no list to remove and nothing is created.
    ///
    /// A model call of the list in flight refuses at once (#1042): the error is
    /// [`std::io::ErrorKind::WouldBlock`] and its text is [`CALLS_RUNNING_REFUSAL`]. Nothing waits
    /// and nothing is changed: both locks taken so far are let go. The call's `claude` process
    /// writes its session file until it is gone, so the list that names it is never removed under
    /// it; deleting again after the call has finished removes the file and then the list. A call
    /// that starts after this took the calls waits for the list's lock held here, so it starts a
    /// new list once the deletion is done.
    pub fn take(list: &Path) -> std::io::Result<Option<Self>> {
        let Some(held) = ListLock::for_delete(list)? else {
            return Ok(None);
        };
        let calls_path = calls_lock_path(list);
        let calls = open_lock_file(&calls_path)?;
        match calls.try_lock() {
            Ok(()) => Ok(Some(Self {
                list: held,
                calls,
                calls_path,
            })),
            Err(std::fs::TryLockError::WouldBlock) => Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                CALLS_RUNNING_REFUSAL,
            )),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }

    /// Remove the calls file and the lock file while both are held, once the list itself is gone,
    /// so nothing of the list is left. Files already gone (removed with the folder) are fine.
    pub fn remove_files(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.calls_path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        self.list.remove_file()
    }
}

impl Drop for DeleteLocks {
    fn drop(&mut self) {
        let _ = self.calls.unlock();
    }
}

impl Drop for ListLock {
    fn drop(&mut self) {
        // Closing the file releases the lock too; unlocking first says so plainly.
        let _ = self.file.unlock();
    }
}

/// Open the lock file, creating it (private to this user) and never truncating it.
fn open_lock_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Whether the file at `path` is still the open, locked `file`. A deletion removes the lock file
/// while it holds it; a taker that waited on that file holds a lock nobody else can see, so it must
/// take the lock again on whatever file is at the path now.
fn still_at_path(file: &File, path: &Path) -> std::io::Result<bool> {
    let on_disk = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let held = file.metadata()?;
        Ok(held.dev() == on_disk.dev() && held.ino() == on_disk.ino())
    }
    #[cfg(not(unix))]
    {
        // Without a file identity to compare, a file still at the path is taken as the same one.
        let _ = (file, on_disk);
        Ok(true)
    }
}

fn take(list: &Path, role: ListRole) -> std::io::Result<ListLock> {
    let path = list_lock_path(list);
    for _ in 0..MAX_RETAKES {
        let file = open_lock_file(&path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                hooks::fire(list, ListPoint::Waiting(role));
                file.lock()?;
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
        if still_at_path(&file, &path)? {
            return Ok(ListLock {
                file,
                path,
                list: list.to_path_buf(),
            });
        }
        // The lock file was removed (the list was deleted) while this taker waited: let go of the
        // old file and take the lock on the new one.
    }
    Err(std::io::Error::other(format!(
        "the lock of {} kept being removed while it was taken",
        list.display()
    )))
}

/// Test seams: a hook per list path, called at each [`ListPoint`] of that list on whatever thread
/// reaches it (a deletion's step runs on a blocking thread, a writer on its own). Tests use it to
/// put a write at an exact point of a deletion instead of racing for it. Compiled only for tests
/// and the `test-support` feature; elsewhere [`fire`](hooks::fire) is an empty call.
pub mod hooks {
    use super::ListPoint;
    use std::path::Path;

    #[cfg(any(test, feature = "test-support"))]
    type Hook = std::sync::Arc<dyn Fn(ListPoint) + Send + Sync>;

    #[cfg(any(test, feature = "test-support"))]
    static HOOKS: std::sync::Mutex<Vec<(std::path::PathBuf, Hook)>> =
        std::sync::Mutex::new(Vec::new());

    /// Call `hook` at every point of the list at `list` until the returned guard is dropped.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set(list: &Path, hook: impl Fn(ListPoint) + Send + Sync + 'static) -> HookGuard {
        let mut hooks = HOOKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        hooks.push((list.to_path_buf(), std::sync::Arc::new(hook)));
        HookGuard(list.to_path_buf())
    }

    /// Removes its list's hook when dropped.
    #[cfg(any(test, feature = "test-support"))]
    pub struct HookGuard(std::path::PathBuf);

    #[cfg(any(test, feature = "test-support"))]
    impl Drop for HookGuard {
        fn drop(&mut self) {
            HOOKS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .retain(|(p, _)| p != &self.0);
        }
    }

    /// Call the hook of the list at `list` at `point`, if a test set one. The hook is called with
    /// the registry unlocked, so it may block, start a writer or take the list's lock.
    #[cfg(any(test, feature = "test-support"))]
    pub fn fire(list: &Path, point: ListPoint) {
        let hook = HOOKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|(p, _)| p == list)
            .map(|(_, h)| h.clone());
        if let Some(hook) = hook {
            hook(point);
        }
    }

    /// Outside tests no hook is ever set.
    #[cfg(not(any(test, feature = "test-support")))]
    #[inline(always)]
    pub fn fire(_list: &Path, _point: ListPoint) {}
}

#[cfg(test)]
mod tests;
