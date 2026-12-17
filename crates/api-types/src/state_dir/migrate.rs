//! The move of an earlier version's state from the cache folder to the app data folder
//! (issue 342). See the parent module for the two folders.
//!
//! # What moves
//!
//! Every top level entry of the old folder except the disposable per-call files (`tmp/`) and
//! Camerata's own `.state-*` files: the CLI's scan caches and ledgers (`<key>.cache.json`,
//! `<key>.ledger.json`), the project lists beside them (`project-<n>-<hash>.repos.json`), the
//! agent finder's rooms and traces kept outside a run, the scan mirrors, and each saved run
//! (`runs/<id>/`) on its own. An entry this version does not know moves too. Source deletion
//! searches both folders and the staging folder, so an entry left behind is still found.
//!
//! # Merge by run id (PO ruling, 2026-12-01)
//!
//! The new folder may already hold runs (a later build ran first, or an earlier move was
//! interrupted). Each entry is compared with the new folder:
//! - not there: it moves;
//! - there and identical (verified byte for byte): an interrupted move already placed it, so the
//!   old copy is removed once the rest has moved;
//! - there and different: neither copy is touched. A run id in both folders is shown in the app
//!   as needing attention, with both locations ([`super::runs_in_both`]).
//!
//! Nothing is ever overwritten. Nothing moves while a run in either folder is live (its lock is
//! held) or another Camerata process is still using the old folder.
//!
//! # How, and what a failure leaves
//!
//! 1. Rename each entry, runs last. A rename that fails puts back every entry renamed before it,
//!    then the copy is tried.
//! 2. Copy into a staging folder inside the new folder, verify every file byte for byte, rename
//!    the staged entries into place (runs last), sync them to disk, and only then remove the old
//!    copies.
//!
//! An old copy is removed in two steps: it is first renamed inside the old folder to a removal
//! name (`.state-removing-run.<id>` for a run, `.state-removing-top.<name>` for any other entry),
//! then removed. A kill part way through the removal leaves only a removal name, which is never
//! read as a run; the next start finishes removing it when its entry is in the new folder.
//!
//! Each run is renamed or placed whole, so a kill at any point leaves every run complete in one
//! folder or the other (a placed run whose old copy was not yet removed is complete in both, and
//! the next start removes the old copy after verifying it). A staging folder holds only copies
//! and is cleared on the next start. Each entry is recorded with its time in
//! `.state-migration.log` in the new folder as it lands (and again if a failed step puts it
//! back), which the app reads for its notice of how many runs moved. Two processes starting together are serialized by a lock in the new folder; a process
//! that keeps the old folder holds a shared lock on it for its lifetime, so no later move pulls
//! the folder out from under it. The locks are files: the move creates `.state-migration.lock`
//! in the new folder and `.state-dir-in-use.lock` in the old one.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Serializes migrations between processes. Lives in the new folder.
const MIGRATION_LOCK: &str = ".state-migration.lock";
/// Held shared by every process that keeps the old folder, exclusive by a migration.
const IN_USE_LOCK: &str = ".state-dir-in-use.lock";
/// Where the copy fallback stages its copy, inside the new folder.
pub(super) const STAGING: &str = ".state-migration-staging";
/// One line per moved entry, `<unix seconds>\tmoved\t<entry>`, in the new folder.
pub(super) const MOVE_LOG: &str = ".state-migration.log";
/// The prefix of an old copy's removal name. See the module docs.
pub(super) const REMOVING: &str = ".state-removing-";
/// The disposable per-call files, left in the cache folder.
const DISPOSABLE: &str = "tmp";
pub(super) const RUNS: &str = "runs";

/// How the entries reached the new folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveMethod {
    Renamed,
    /// Copied, verified byte for byte, then the old copy removed.
    Copied,
}

/// What [`migrate`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationOutcome {
    /// The old folder holds nothing to move. The new folder is used.
    NothingToMove,
    /// The movable entries moved, or were already in place. The new folder is used.
    Moved {
        method: MoveMethod,
        /// Every entry now only in the new folder (runs as `runs/<id>`).
        entries: Vec<String>,
        /// Old copies that verified in the new folder but could not be removed from the old one.
        leftovers: Vec<String>,
        /// Entries in both folders with different contents, left untouched in both.
        in_both: Vec<String>,
    },
    /// Nothing moved; the old folder is as it was and stays in use (the new one has no runs).
    KeptOld { reason: String },
    /// Nothing moved; the new folder already has runs and stays in use. The old folder is as
    /// it was and the move is tried again on the next start.
    Postponed { reason: String },
}

impl MigrationOutcome {
    /// Whether the caller keeps using the old folder.
    pub fn keeps_old(&self) -> bool {
        matches!(self, Self::KeptOld { .. })
    }

    /// The one line the operator sees about the move, if there is anything to say.
    pub fn log_line(&self, old: &Path, new: &Path) -> Option<String> {
        let (old, new) = (old.display(), new.display());
        match self {
            Self::NothingToMove => None,
            Self::Moved {
                method,
                entries,
                leftovers,
                in_both,
            } => {
                let how = match method {
                    MoveMethod::Renamed => "renamed",
                    MoveMethod::Copied => "copied and verified",
                };
                let runs: Vec<&str> = entries.iter().filter_map(|e| run_id_of(e)).collect();
                let mut line = if entries.is_empty() {
                    String::new()
                } else {
                    format!(
                        "[camerata] Moved {} saved runs ({}) and {} other files and folders \
                         from {old} to {new} ({how}).",
                        runs.len(),
                        if runs.is_empty() {
                            "none".to_string()
                        } else {
                            runs.join(" ")
                        },
                        entries.len() - runs.len()
                    )
                };
                if !leftovers.is_empty() {
                    line.push_str(&format!(
                        " These old copies could not be removed and are still there: {}.",
                        leftovers.join(" ")
                    ));
                }
                if !in_both.is_empty() {
                    line.push_str(&format!(
                        " These are in both {old} and {new} with different contents and were \
                         left untouched in both: {}.",
                        in_both.join(" ")
                    ));
                }
                let line = line.trim_start().to_string();
                (!line.is_empty()).then(|| {
                    if line.starts_with("[camerata]") {
                        line
                    } else {
                        format!("[camerata] {line}")
                    }
                })
            }
            Self::KeptOld { reason } => Some(format!(
                "[camerata] Saved runs stay in {old} for now and were not moved to {new}: \
                 {reason}. Nothing was deleted and the move is tried again on the next start."
            )),
            Self::Postponed { reason } => Some(format!(
                "[camerata] Saved runs in {old} were not moved to {new} this time: {reason}. \
                 Nothing was deleted and the move is tried again on the next start."
            )),
        }
    }
}

/// The run id of a `runs/<id>` entry name.
pub(super) fn run_id_of(entry: &str) -> Option<&str> {
    entry
        .strip_prefix(RUNS)
        .and_then(|rest| rest.strip_prefix('/'))
}

/// The name, in the old folder, that the old copy of `entry` is renamed to before it is removed.
pub fn removal_name(entry: &str) -> String {
    match run_id_of(entry) {
        Some(id) => format!("{REMOVING}run.{id}"),
        None => format!("{REMOVING}top.{entry}"),
    }
}

/// The entry a removal name stands for (`runs/<id>` or a top level name).
fn entry_of_removal(name: &str) -> Option<String> {
    let rest = name.strip_prefix(REMOVING)?;
    if let Some(id) = rest.strip_prefix("run.") {
        Some(format!("{RUNS}/{id}"))
    } else {
        rest.strip_prefix("top.").map(str::to_string)
    }
}

/// Every old copy under `dir` that a move renamed for removal and has not finished removing, with
/// the entry it stands for. Source deletion searches these too.
pub fn removal_leftovers(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, String)> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            entry_of_removal(&name).map(|entry| (e.path(), entry))
        })
        .collect();
    out.sort();
    out
}

/// The file operations a move can fail at, injected so tests reach every failure branch.
pub(crate) trait Ops {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()>;
    fn copy_file(&self, from: &Path, to: &Path) -> std::io::Result<u64>;
    /// Remove a verified old copy: a folder with everything in it, or a file or link.
    fn remove(&self, path: &Path) -> std::io::Result<()> {
        remove_entry(path)
    }
}

/// Remove `path`: a folder with everything in it (links inside are removed, never followed), or
/// a file or link.
pub(crate) fn remove_entry(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

struct RealOps;

impl Ops for RealOps {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::rename(from, to)
    }
    fn copy_file(&self, from: &Path, to: &Path) -> std::io::Result<u64> {
        std::fs::copy(from, to)
    }
}

/// Move the state an earlier version left in `old` to `new`. See the module docs.
pub fn migrate(old: &Path, new: &Path) -> MigrationOutcome {
    migrate_with(old, new, &RealOps)
}

pub(crate) fn migrate_with(old: &Path, new: &Path, ops: &dyn Ops) -> MigrationOutcome {
    migrate_holding(old, new, ops).0
}

/// The folder this process uses for the default location, decided once per `(new, old)` pair
/// and kept, so every caller in the process agrees.
pub(super) fn settled(new: &Path, old: &Path) -> PathBuf {
    static SETTLED: Mutex<Vec<(PathBuf, PathBuf, PathBuf)>> = Mutex::new(Vec::new());
    static HELD: Mutex<Vec<File>> = Mutex::new(Vec::new());
    // A test never reads, moves or writes the real folders of the machine it runs on: a cargo
    // test binary gets a temp folder, and a binary a test started refuses here and exits (#632).
    // Asked first, so one folder serving as both defaults is guarded too.
    if super::under_test_outside_temp(new, old) {
        return super::test_state_dir();
    }
    if new == old {
        return new.to_path_buf();
    }
    let mut settled = SETTLED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, _, root)) = settled.iter().find(|(n, o, _)| n == new && o == old) {
        return root.clone();
    }
    let (outcome, in_use) = migrate_holding(old, new, &RealOps);
    if let Some(line) = outcome.log_line(old, new) {
        crate::print::errln!("{line}");
    }
    if let Some(file) = in_use {
        HELD.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(file);
    }
    let root = if outcome.keeps_old() {
        old.to_path_buf()
    } else {
        new.to_path_buf()
    };
    settled.push((new.to_path_buf(), old.to_path_buf(), root.clone()));
    root
}

/// [`migrate_with`], also returning the shared lock on the old folder when it is kept, taken
/// while the migration lock is still held so no other process can move the folder in between.
fn migrate_holding(old: &Path, new: &Path, ops: &dyn Ops) -> (MigrationOutcome, Option<File>) {
    if movable_entries(old).is_empty() && removal_leftovers(old).is_empty() {
        return (MigrationOutcome::NothingToMove, None);
    }
    if new.starts_with(old) || old.starts_with(new) {
        return not_moved(old, new, "one folder is inside the other".to_string());
    }
    if let Err(e) = create_private_dir(new) {
        return not_moved(
            old,
            new,
            format!("{} could not be created ({e})", new.display()),
        );
    }
    let _migration = match lock_file(&new.join(MIGRATION_LOCK)) {
        Ok(file) => match file.lock() {
            Ok(()) => file,
            Err(e) => return not_moved(old, new, format!("the move could not be locked ({e})")),
        },
        Err(e) => return not_moved(old, new, format!("the move could not be locked ({e})")),
    };
    // Another process may have moved everything while this one waited for the lock.
    let entries = movable_entries(old);
    if entries.is_empty() && removal_leftovers(old).is_empty() {
        return (MigrationOutcome::NothingToMove, None);
    }
    let outcome = {
        let in_use = match lock_file(&old.join(IN_USE_LOCK)) {
            Ok(file) => file,
            Err(e) => {
                return not_moved(
                    old,
                    new,
                    format!("the old folder could not be locked ({e})"),
                )
            }
        };
        match in_use.try_lock() {
            Ok(()) => {
                finish_removals(old, new, ops);
                if entries.is_empty() {
                    MigrationOutcome::NothingToMove
                } else {
                    move_entries(old, new, &entries, ops)
                }
            }
            // Only unfinished removals: they wait for a start that can lock the old folder.
            Err(_) if entries.is_empty() => MigrationOutcome::NothingToMove,
            Err(std::fs::TryLockError::WouldBlock) => not_moved_outcome(
                new,
                "another Camerata process is still using the old folder".to_string(),
            ),
            Err(std::fs::TryLockError::Error(e)) => {
                not_moved_outcome(new, format!("the old folder could not be locked ({e})"))
            }
        }
        // The exclusive lock is released here, before the shared one is taken below.
    };
    if outcome.keeps_old() {
        let held = hold_shared(old);
        (outcome, held)
    } else {
        (outcome, None)
    }
}

/// Nothing moved: keep the old folder when the new one has no runs (so this process sees every
/// run), else keep the new one. See [`MigrationOutcome::Postponed`].
fn not_moved_outcome(new: &Path, reason: String) -> MigrationOutcome {
    if has_runs(new) {
        MigrationOutcome::Postponed { reason }
    } else {
        MigrationOutcome::KeptOld { reason }
    }
}

/// [`not_moved_outcome`], with the shared lock on the old folder taken when it is kept.
fn not_moved(old: &Path, new: &Path, reason: String) -> (MigrationOutcome, Option<File>) {
    let outcome = not_moved_outcome(new, reason);
    let held = if outcome.keeps_old() {
        hold_shared(old)
    } else {
        None
    };
    (outcome, held)
}

fn hold_shared(old: &Path) -> Option<File> {
    let file = lock_file(&old.join(IN_USE_LOCK)).ok()?;
    file.try_lock_shared().ok()?;
    Some(file)
}

/// The checks that need the locks, then the rename and, when it fails, the copy.
fn move_entries(old: &Path, new: &Path, entries: &[String], ops: &dyn Ops) -> MigrationOutcome {
    for folder in [old, new] {
        if let Some(run) = run_in_use(folder) {
            return not_moved_outcome(
                new,
                format!(
                    "the saved run {run} in {} is in use by another process",
                    folder.display()
                ),
            );
        }
    }
    // A staging folder left by an interrupted attempt holds only copies: an original is removed
    // only after its copy is verified in place in the new folder.
    let staging = new.join(STAGING);
    if std::fs::symlink_metadata(&staging).is_ok() {
        if let Err(e) = std::fs::remove_dir_all(&staging) {
            return not_moved_outcome(new, format!("an earlier staging folder remains ({e})"));
        }
    }
    let (mut placed, mut in_both, mut to_move) = (Vec::new(), Vec::new(), Vec::new());
    for name in entries {
        let dest = new.join(name);
        if std::fs::symlink_metadata(&dest).is_err() {
            to_move.push(name.clone());
        } else if verify_tree(&old.join(name), &dest).is_ok() {
            // An interrupted move placed it; the old copy goes once the rest has moved.
            placed.push(name.clone());
        } else {
            in_both.push(name.clone());
        }
    }
    let moves_runs = to_move.iter().any(|n| run_id_of(n).is_some());
    if moves_runs {
        if let Err(e) = create_private_dir(&new.join(RUNS)) {
            return not_moved_outcome(
                new,
                format!("{} could not be created ({e})", new.join(RUNS).display()),
            );
        }
    }
    let method = if to_move.is_empty() {
        MoveMethod::Renamed
    } else {
        match rename_all(old, new, &to_move, ops, Some(new)) {
            Ok(()) => MoveMethod::Renamed,
            Err(Undo::Stuck(reason)) => return not_moved_outcome(new, reason),
            Err(Undo::RolledBack(rename_failure)) => {
                match copy_verify_place(old, new, &to_move, ops) {
                    Ok(()) => MoveMethod::Copied,
                    Err(Undo::RolledBack(e)) => {
                        // Only an empty runs folder this move created; one with runs stays.
                        let _ = std::fs::remove_dir(new.join(RUNS));
                        return not_moved_outcome(
                            new,
                            format!("renaming failed ({rename_failure}) and copying failed ({e})"),
                        );
                    }
                    Err(Undo::Stuck(reason)) => return not_moved_outcome(new, reason),
                }
            }
        }
    };
    // Every entry in `to_move` and `placed` is now verified in place in the new folder.
    let copied = if method == MoveMethod::Copied {
        to_move.clone()
    } else {
        Vec::new()
    };
    let removable: Vec<String> = placed.iter().chain(copied.iter()).cloned().collect();
    let leftovers = remove_old_copies(old, new, &removable, ops);
    // The old runs folder, once every run has left it.
    let _ = std::fs::remove_dir(old.join(RUNS));
    // A placed entry landed in an earlier, interrupted start; it is recorded again now (the
    // count reads each run once).
    for name in &placed {
        record(new, "moved", name);
    }
    let mut moved: Vec<String> = placed.into_iter().chain(to_move).collect();
    moved.sort_by_key(|n| (run_id_of(n).is_some(), n.clone()));
    MigrationOutcome::Moved {
        method,
        entries: moved,
        leftovers,
        in_both,
    }
}

/// Append one line, `<unix seconds>\t<what>\t<entry>`, to the move log in `new`: `moved` as an
/// entry lands there, `returned` when a failed step puts it back. A failure to record loses only
/// the notice, never a run, so it is not an error.
fn record(new: &Path, what: &str, entry: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Ok(mut log) = options.open(new.join(MOVE_LOG)) {
        let _ = log.write_all(format!("{now}\t{what}\t{entry}\n").as_bytes());
    }
}

/// Why a step failed, and whether everything it did was undone.
enum Undo {
    /// Everything was put back: the folders are as they were before the step.
    RolledBack(String),
    /// Something could not be put back. The old folder still holds every original.
    Stuck(String),
}

/// Rename `entries` from `from` to `to` in order; on a failure, rename the done ones back. With
/// `log`, each entry is recorded in that folder's move log as it lands and as it is put back.
fn rename_all(
    from: &Path,
    to: &Path,
    entries: &[String],
    ops: &dyn Ops,
    log: Option<&Path>,
) -> Result<(), Undo> {
    for (i, name) in entries.iter().enumerate() {
        let Err(e) = ops.rename(&from.join(name), &to.join(name)) else {
            if let Some(log) = log {
                record(log, "moved", name);
            }
            continue;
        };
        let failure = format!("{name}: {e}");
        for done in entries[..i].iter().rev() {
            if let Err(back) = ops.rename(&to.join(done), &from.join(done)) {
                return Err(Undo::Stuck(format!(
                    "moving {failure} failed and {} could not be put back in {} ({back})",
                    done,
                    from.display()
                )));
            }
            if let Some(log) = log {
                record(log, "returned", done);
            }
        }
        return Err(Undo::RolledBack(failure));
    }
    Ok(())
}

/// Copy every entry into the staging folder, verify it, and rename it into place. The old
/// folder is only read.
fn copy_verify_place(
    old: &Path,
    new: &Path,
    entries: &[String],
    ops: &dyn Ops,
) -> Result<(), Undo> {
    let staging = new.join(STAGING);
    let staged = (|| -> std::io::Result<()> {
        create_private_dir(&staging)?;
        for name in entries {
            let dst = staging.join(name);
            if let Some(parent) = dst.parent() {
                create_private_dir(parent)?;
            }
            copy_tree(&old.join(name), &dst, ops)?;
            verify_tree(&old.join(name), &dst)?;
        }
        Ok(())
    })();
    if let Err(e) = staged {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(Undo::RolledBack(e.to_string()));
    }
    match rename_all(&staging, new, entries, ops, Some(new)) {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&staging);
            Ok(())
        }
        Err(Undo::RolledBack(e)) => {
            let _ = std::fs::remove_dir_all(&staging);
            Err(Undo::RolledBack(e))
        }
        Err(stuck) => Err(stuck),
    }
}

/// Remove the old copies of entries that are verified in place in the new folder: sync the new
/// copy to disk, rename the old copy to its removal name, then remove it. What cannot be removed
/// is returned, for the log line. A link is removed as a link, never followed.
fn remove_old_copies(old: &Path, new: &Path, entries: &[String], ops: &dyn Ops) -> Vec<String> {
    let mut leftovers = Vec::new();
    // The folders the new copies were renamed into, so the renames themselves are on disk.
    let synced_folders = sync_folder(new).and_then(|()| match sync_folder(&new.join(RUNS)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    });
    for name in entries {
        let path = old.join(name);
        if std::fs::symlink_metadata(&path).is_err() {
            continue;
        }
        // A power cut must not lose both copies: the new one is on disk before the old one goes.
        let removing = old.join(removal_name(name));
        let synced = synced_folders.is_ok() && sync_tree(&new.join(name)).is_ok();
        if !synced || ops.rename(&path, &removing).is_err() {
            leftovers.push(path.display().to_string());
        } else if ops.remove(&removing).is_err() {
            leftovers.push(removing.display().to_string());
        }
    }
    leftovers
}

/// Finish removing every old copy an interrupted start renamed for removal, when its entry is in
/// the new folder (it was verified there before the rename). One whose entry is not there is
/// left alone; source deletion still finds it.
fn finish_removals(old: &Path, new: &Path, ops: &dyn Ops) {
    for (path, entry) in removal_leftovers(old) {
        if std::fs::symlink_metadata(new.join(&entry)).is_ok() {
            let _ = ops.remove(&path);
        }
    }
}

/// Flush every file under `path` (and each folder, for its names) to disk. Links are not
/// followed.
fn sync_tree(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_dir() {
        for entry in std::fs::read_dir(path)? {
            sync_tree(&entry?.path())?;
        }
        return sync_folder(path);
    }
    File::open(path)?.sync_all()
}

/// Flush a folder's names to disk.
fn sync_folder(path: &Path) -> std::io::Result<()> {
    File::open(path)?.sync_all()
}

fn copy_tree(src: &Path, dst: &Path, ops: &dyn Ops) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(src)?;
    let kind = meta.file_type();
    if kind.is_symlink() {
        let target = std::fs::read_link(src)?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, dst)
        }
        #[cfg(not(unix))]
        {
            let _ = (target, dst);
            Err(std::io::Error::other(format!(
                "{} is a link, which this platform cannot copy",
                src.display()
            )))
        }
    } else if kind.is_dir() {
        std::fs::create_dir(dst)?;
        let mut names: Vec<_> = std::fs::read_dir(src)?
            .map(|e| e.map(|e| e.file_name()))
            .collect::<Result<_, _>>()?;
        names.sort();
        for name in names {
            copy_tree(&src.join(&name), &dst.join(&name), ops)?;
        }
        // Last, so a folder that is not writable by its owner is still filled first.
        std::fs::set_permissions(dst, meta.permissions())
    } else {
        ops.copy_file(src, dst).map(|_| ())
    }
}

/// `Ok` when `dst` holds exactly what `src` holds: the same names, links and bytes.
fn verify_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    let differs = |what: &str| {
        Err(std::io::Error::other(format!(
            "the copy of {} does not match ({what})",
            src.display()
        )))
    };
    let (a, b) = (
        std::fs::symlink_metadata(src)?,
        std::fs::symlink_metadata(dst)?,
    );
    if a.file_type().is_symlink() {
        if !b.file_type().is_symlink() || std::fs::read_link(src)? != std::fs::read_link(dst)? {
            return differs("link");
        }
        return Ok(());
    }
    if a.is_dir() {
        if !b.is_dir() {
            return differs("not a folder");
        }
        let names = |p: &Path| -> std::io::Result<Vec<std::ffi::OsString>> {
            let mut n: Vec<_> = std::fs::read_dir(p)?
                .map(|e| e.map(|e| e.file_name()))
                .collect::<Result<_, _>>()?;
            n.sort();
            Ok(n)
        };
        let listed = names(src)?;
        if listed != names(dst)? {
            return differs("entries");
        }
        for name in listed {
            verify_tree(&src.join(&name), &dst.join(&name))?;
        }
        return Ok(());
    }
    if !b.is_file() || a.len() != b.len() {
        return differs("size");
    }
    let (mut fa, mut fb) = (File::open(src)?, File::open(dst)?);
    let (mut ba, mut bb) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let n = read_full(&mut fa, &mut ba)?;
        let m = read_full(&mut fb, &mut bb)?;
        if n != m || ba[..n] != bb[..m] {
            return differs("bytes");
        }
        if n == 0 {
            return Ok(());
        }
    }
}

/// Read until `buf` is full or the file ends.
fn read_full(file: &mut File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// The entries of `old` to move: its top level entries, each saved run as `runs/<id>`, runs
/// last. Empty when `old` does not exist.
fn movable_entries(old: &Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(old) else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for name in read
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n != DISPOSABLE && !n.starts_with(".state-"))
    {
        let runs_folder =
            name == RUNS && std::fs::symlink_metadata(old.join(RUNS)).is_ok_and(|m| m.is_dir());
        if !runs_folder {
            names.push(name);
            continue;
        }
        if let Ok(runs) = std::fs::read_dir(old.join(RUNS)) {
            names.extend(
                runs.flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .map(|id| format!("{RUNS}/{id}")),
            );
        }
    }
    names.sort_by_key(|n| (run_id_of(n).is_some(), n.clone()));
    names
}

/// True when `root/runs` holds at least one saved run.
pub(super) fn has_runs(root: &Path) -> bool {
    std::fs::read_dir(root.join(RUNS))
        .is_ok_and(|read| read.flatten().any(|e| e.path().join("run.json").is_file()))
}

/// The id of a run under `root` whose lock is held by a live process, if any (the run store's
/// lock probe). A lock that cannot be probed counts as held: moving a run out from under its
/// worker is the one thing to avoid.
fn run_in_use(root: &Path) -> Option<String> {
    let read = std::fs::read_dir(root.join(RUNS)).ok()?;
    for entry in read.flatten() {
        let lock = entry.path().join("lock.json");
        if std::fs::symlink_metadata(&lock).is_err() {
            continue;
        }
        let held = match File::open(&lock) {
            Ok(file) => match file.try_lock_shared() {
                Ok(()) => {
                    let _ = file.unlock();
                    false
                }
                Err(_) => true,
            },
            Err(_) => true,
        };
        if held {
            return Some(entry.file_name().to_string_lossy().into_owned());
        }
    }
    None
}

fn lock_file(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Create `dir` and its missing parents; `dir` itself, when created here, is private to the
/// owner. An existing folder keeps its mode.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && dir.is_dir() => Ok(()),
        other => other,
    }
}

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod tests;
