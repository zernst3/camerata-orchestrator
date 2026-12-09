//! The schedule store (#491): one inspection schedule per project, one small JSON file each,
//! at `<data_dir>/camerata/schedules/<project_id>.json` beside the inspections folder.
//!
//! # What this store does
//!
//! It persists the [`ScheduleRecord`] of `camerata_app_core::inspection_schedule`. Every save
//! and resume is judged by that module's pure functions first; a refused change writes
//! nothing. The live facts a save needs (released inspection, spend limit, key check) are
//! passed in by the caller: their sources are #420, #673 and #505, and this store never looks
//! them up itself.
//!
//! # Writes
//!
//! A write is atomic: the JSON goes to a temp file in the same folder, then is renamed over the
//! project's file, so a crash leaves the old schedule or the new one, never half of each. The
//! temp name carries the process id and a counter, because the app and the command line may
//! both write a schedule: with one shared temp name one writer could rename the other's
//! half-written file into place. Every read-modify-write change (pause, resume and a save that
//! keeps the paused flag) holds a lock: an in-process mutex, then an OS file lock (`flock`, via
//! `fs2`) on `schedules.lock` beside the folder, so the app and any number of command-line runs
//! never lose one another's change (PO ruling on #491, 2026-12-07). The lock file holds nothing
//! and is left in place.
//!
//! # Reads
//!
//! Nothing is cached: every read goes to the file, so a change the command line makes is seen
//! by the running app at once. A missing file is no schedule. A file that cannot be read, does
//! not parse, carries an unknown key, has another version or holds a record that is not well
//! formed is [`StoredSchedule::Unreadable`]: it is reported (a warning in the log, and
//! [`UNREADABLE_SENTENCE`] for the operator) and treated as no schedule, never as due. It is
//! left in place, not moved aside, so it keeps being reported until the operator sets the
//! schedule again, which replaces it.
//!
//! # Who uses it
//!
//! `camerata schedule set | show | pause | resume` (#491) writes and reads it; the live facts a
//! save needs are gathered by [`crate::schedule_facts`]. It is not wired into the app state and
//! no route serves it yet: the Schedule panel (#500) comes later. When it is wired, project
//! deletion must remove the project's schedule file too.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use camerata_app_core::inspection_schedule::{
    KeyCheck, Refusal, SaveFacts, ScheduleInput, ScheduleRecord, UNREADABLE_SENTENCE,
};
use serde::{Deserialize, Serialize};

/// The folder under `<data_dir>/camerata` that holds the schedule files.
pub const DIR_NAME: &str = "schedules";

/// On-disk schema version of one project's schedule file.
const FILE_VERSION: u32 = 1;

/// What is stored for a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredSchedule {
    /// No file: the project has no schedule.
    None,
    /// A readable, well formed schedule.
    Set(ScheduleRecord),
    /// A file exists but cannot be used. Treated as no schedule, never as due.
    Unreadable,
}

impl StoredSchedule {
    /// The schedule to act on. `None` both when there is none and when the file is unreadable.
    pub fn schedule(&self) -> Option<&ScheduleRecord> {
        match self {
            StoredSchedule::Set(record) => Some(record),
            StoredSchedule::None | StoredSchedule::Unreadable => None,
        }
    }

    /// The sentence to show the operator about the stored file, if any.
    pub fn notice(&self) -> Option<&'static str> {
        match self {
            StoredSchedule::Unreadable => Some(UNREADABLE_SENTENCE),
            StoredSchedule::None | StoredSchedule::Set(_) => None,
        }
    }
}

/// Why a store change did not happen.
#[derive(Debug)]
pub enum ScheduleError {
    /// The change was refused; nothing was written.
    Refused(Refusal),
    /// Pause or resume of a project with no schedule.
    NoSchedule,
    /// Pause or resume of a project whose schedule file cannot be read.
    Unreadable,
    /// The file could not be written.
    Io(std::io::Error),
}

impl std::fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScheduleError::Refused(r) => f.write_str(r.sentence()),
            ScheduleError::NoSchedule => f.write_str("This project has no schedule."),
            ScheduleError::Unreadable => f.write_str(UNREADABLE_SENTENCE),
            ScheduleError::Io(e) => write!(f, "The schedule could not be saved: {e}"),
        }
    }
}

impl std::error::Error for ScheduleError {}

/// The file's shape: a version and the record, and nothing else.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleFile {
    version: u32,
    schedule: ScheduleRecord,
}

/// File-backed store of inspection schedules, one file per project. `Clone` is a shallow handle.
#[derive(Clone, Debug)]
pub struct ScheduleStore {
    dir: Arc<PathBuf>,
    /// Serializes read-modify-write changes within this process.
    write_lock: Arc<Mutex<()>>,
}

impl ScheduleStore {
    /// A store over `dir` (normally [`ScheduleStore::default_dir`]). Nothing is read or created
    /// until it is used.
    pub fn at(dir: PathBuf) -> Self {
        Self {
            dir: Arc::new(dir),
            write_lock: Arc::default(),
        }
    }

    /// `<data_dir>/camerata/schedules`, if a data folder can be resolved.
    pub fn default_dir() -> Option<PathBuf> {
        crate::app_dirs::camerata_dir().map(|d| d.join(DIR_NAME))
    }

    /// The folder the store persists into.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The OS lock file every change holds: `schedules.lock` beside the schedule folder, so the
    /// folder holds only schedule files.
    pub fn lock_file(&self) -> PathBuf {
        self.dir.with_extension("lock")
    }

    /// The file one project's schedule is stored in. The project id is encoded with
    /// [`crate::inspections::file_stem`], so any id is one safe path component and two ids
    /// never share a file.
    pub fn file_for(&self, project_id: &str) -> PathBuf {
        self.dir.join(format!(
            "{}.json",
            crate::inspections::file_stem(project_id)
        ))
    }

    /// What is stored for `project_id`.
    pub async fn load(&self, project_id: &str) -> StoredSchedule {
        let path = self.file_for(project_id);
        blocking(move || Ok(read_file(&path)))
            .await
            .unwrap_or(StoredSchedule::Unreadable)
    }

    /// Judge and store a schedule. A refusal writes nothing. Replacing a schedule keeps its
    /// paused flag, so editing a paused schedule never starts spend by itself; resuming is its
    /// own step with its own check.
    pub async fn save(
        &self,
        project_id: &str,
        input: ScheduleInput,
        facts: SaveFacts,
    ) -> Result<ScheduleRecord, ScheduleError> {
        let mut record = camerata_app_core::inspection_schedule::validate_save(&input, &facts)
            .map_err(ScheduleError::Refused)?;
        self.change(project_id, move |stored| {
            record.paused = stored.schedule().is_some_and(|r| r.paused);
            Ok(record)
        })
        .await
    }

    /// Pause the project's schedule. Needs no check.
    pub async fn pause(&self, project_id: &str) -> Result<ScheduleRecord, ScheduleError> {
        self.change(project_id, |stored| {
            existing(stored).map(camerata_app_core::inspection_schedule::pause)
        })
        .await
    }

    /// Resume the project's schedule after the key check. A refusal writes nothing.
    pub async fn resume(
        &self,
        project_id: &str,
        key_check: KeyCheck,
    ) -> Result<ScheduleRecord, ScheduleError> {
        self.change(project_id, move |stored| {
            camerata_app_core::inspection_schedule::validate_resume(existing(stored)?, key_check)
                .map_err(ScheduleError::Refused)
        })
        .await
    }

    /// Read the project's file, let `decide` compute the new record from it, and write that
    /// record atomically, all under the write lock. An `Err` from `decide` writes nothing.
    async fn change<F>(&self, project_id: &str, decide: F) -> Result<ScheduleRecord, ScheduleError>
    where
        F: FnOnce(&StoredSchedule) -> Result<ScheduleRecord, ScheduleError> + Send + 'static,
    {
        let dir = Arc::clone(&self.dir);
        let path = self.file_for(project_id);
        let lock_path = self.lock_file();
        let lock = Arc::clone(&self.write_lock);
        blocking(move || {
            let _guard = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _os_lock = os_lock(&lock_path).map_err(ScheduleError::Io)?;
            let record = decide(&read_file(&path))?;
            write_atomically(&dir, &path, &record).map_err(ScheduleError::Io)?;
            Ok(record)
        })
        .await
    }
}

/// Take the OS file lock at `lock_path`, waiting while another process holds it. The lock is
/// released when the returned file is dropped (or the process ends). The wait runs on the
/// blocking pool, never on an async worker.
fn os_lock(lock_path: &Path) -> std::io::Result<std::fs::File> {
    use fs2::FileExt;

    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)?;
    file.lock_exclusive()?;
    Ok(file)
}

/// The schedule a pause or resume acts on.
fn existing(stored: &StoredSchedule) -> Result<&ScheduleRecord, ScheduleError> {
    match stored {
        StoredSchedule::Set(record) => Ok(record),
        StoredSchedule::None => Err(ScheduleError::NoSchedule),
        StoredSchedule::Unreadable => Err(ScheduleError::Unreadable),
    }
}

/// Run blocking file work off the async executor. A task that panicked or was cancelled is an
/// I/O error, never a silent success.
async fn blocking<T, F>(work: F) -> Result<T, ScheduleError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, ScheduleError> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| ScheduleError::Io(std::io::Error::other(e)))?
}

/// Read and judge one project's file. See the module docs for what counts as unreadable.
fn read_file(path: &Path) -> StoredSchedule {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return StoredSchedule::None,
        Err(e) => return unreadable(path, &e.to_string()),
    };
    match serde_json::from_str::<ScheduleFile>(&text) {
        Ok(file) if file.version != FILE_VERSION => {
            unreadable(path, &format!("unsupported version {}", file.version))
        }
        Ok(file) if !file.schedule.is_well_formed() => {
            unreadable(path, "the record breaks a schedule rule")
        }
        Ok(file) => StoredSchedule::Set(file.schedule),
        Err(e) => unreadable(path, &e.to_string()),
    }
}

/// Report an unreadable file and treat it as no schedule. The file holds no secret, but only
/// the path and the reason are logged, never its text.
fn unreadable(path: &Path, reason: &str) -> StoredSchedule {
    tracing::warn!(
        file = %path.display(),
        reason,
        "schedule file could not be read; treated as no schedule"
    );
    StoredSchedule::Unreadable
}

/// Distinguishes temp files written by one process, see the module docs.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `record` to `path` through a temp file in the same folder, then rename.
fn write_atomically(dir: &Path, path: &Path, record: &ScheduleRecord) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let json = serde_json::to_vec_pretty(&ScheduleFileRef {
        version: FILE_VERSION,
        schedule: record,
    })
    .map_err(std::io::Error::other)?;
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.tmp-{}-{n}", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Borrowing twin of [`ScheduleFile`] for writing.
#[derive(Serialize)]
struct ScheduleFileRef<'a> {
    version: u32,
    schedule: &'a ScheduleRecord,
}

#[cfg(test)]
#[path = "schedules_tests.rs"]
mod tests;
