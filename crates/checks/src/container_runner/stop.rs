//! Stopping a phase: its container is removed however the phase ends early, and the copy's size
//! is watched while it runs.
//!
//! Killing the container command line does not stop the container: the engine runs it on the
//! command line's behalf, and `--rm` removes it only once its command ends. So a phase that ends
//! early must remove its container by name:
//! - at its timeout or past the copy size cap, the runner removes it and says so in the sentence;
//! - when the check itself is dropped mid-phase (an operator stop, a forced stop, a task abort,
//!   a quit that drops the check) or panics, [`RemoveOnDrop`] STARTS the `rm -f` command line right in
//!   `Drop` (a started child process outlives the app, which a thread or a task would not), and
//!   [`CopyGuard`] deletes the copy only AFTER that removal has answered: a container still
//!   running would otherwise write into a folder being deleted and leave part of the client's
//!   source behind. A copy that cannot be fully deleted is logged and recorded.
//!
//! A process killed outright (power loss, `kill -9`) runs no code at all, and an app that quits
//! while a removal is under way leaves the copy folder (the removal itself runs on); HARDENING.md
//! section 5 lists both as open items with the command that finds what they left.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::copy::{dir_size, WorktreeCopy};
use super::process::{CliInvocation, ContainerCli, PendingRemoval};
use super::record::ContainerRunRecord;

/// How often the copy's size is measured while a phase runs. The cap is checked at least this
/// far apart: a step can write for longer than this past the cap before it is stopped (one walk
/// of a large tree takes its own time).
pub(super) const COPY_SIZE_POLL: Duration = Duration::from_secs(1);

/// How a copy is deleted (a seam, so a test can make the deletion fail).
pub(super) type Deleter = Arc<dyn Fn(WorktreeCopy) -> io::Result<()> + Send + Sync>;

/// The deletion that deletes: [`WorktreeCopy::close`].
pub(super) fn real_deleter() -> Deleter {
    Arc::new(WorktreeCopy::close)
}

/// The removals the phase guards of one check started when they were dropped, for the
/// [`CopyGuard`] of the same check to wait for before it deletes the copy.
#[derive(Clone, Default)]
pub(super) struct Removals(Arc<Mutex<Vec<Box<dyn PendingRemoval>>>>);

impl Removals {
    fn push(&self, removal: Box<dyn PendingRemoval>) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(removal);
    }

    fn take(&self) -> Vec<Box<dyn PendingRemoval>> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

/// Removes the named container when dropped while armed. The runner arms one per phase and
/// disarms it once the phase's command line has ended on its own (`--rm` then removes the
/// container) or once it has removed the container itself.
pub(super) struct RemoveOnDrop {
    armed: Option<(Arc<dyn ContainerCli>, CliInvocation, String)>,
    removals: Removals,
}

impl RemoveOnDrop {
    pub(super) fn new(
        cli: Arc<dyn ContainerCli>,
        inv: CliInvocation,
        name: String,
        removals: Removals,
    ) -> Self {
        Self {
            armed: Some((cli, inv, name)),
            removals,
        }
    }

    /// The container needs no removal from here.
    pub(super) fn disarm(&mut self) {
        self.armed = None;
    }
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let Some((cli, inv, name)) = self.armed.take() else {
            return;
        };
        // Started here, not on a thread: the `rm -f` child exists before this returns, so it
        // runs on even if the app exits the next instant. The copy guard waits for it.
        self.removals.push(cli.start_remove(&inv, &name));
    }
}

/// Owns a check's copy of the worktree. Finished normally, [`CopyGuard::finish`] deletes it; if
/// the check is dropped first, this deletes it on its own thread once the container removals
/// that [`RemoveOnDrop`] started have answered.
pub(super) struct CopyGuard {
    copy: Option<WorktreeCopy>,
    removals: Removals,
    deleter: Deleter,
    record: Arc<Mutex<Option<ContainerRunRecord>>>,
}

impl CopyGuard {
    pub(super) fn new(
        copy: WorktreeCopy,
        removals: Removals,
        deleter: Deleter,
        record: Arc<Mutex<Option<ContainerRunRecord>>>,
    ) -> Self {
        Self {
            copy: Some(copy),
            removals,
            deleter,
            record,
        }
    }

    /// The copy's folder.
    pub(super) fn path(&self) -> &Path {
        self.copy
            .as_ref()
            .map(WorktreeCopy::path)
            .unwrap_or_else(|| Path::new(""))
    }

    /// Delete the copy off the runtime threads (an installed dependency tree can take seconds).
    /// A deletion that fails is logged and returned as the sentence for the run record.
    pub(super) async fn finish(&mut self) -> Option<String> {
        let copy = self.copy.take()?;
        let path = copy.path().to_path_buf();
        let deleter = self.deleter.clone();
        let result = tokio::task::spawn_blocking(move || deleter(copy))
            .await
            .map_err(io::Error::other)
            .and_then(|r| r);
        result.err().map(|e| delete_warning(&path, &e.to_string()))
    }
}

impl Drop for CopyGuard {
    fn drop(&mut self) {
        let Some(copy) = self.copy.take() else {
            return;
        };
        let removals = self.removals.take();
        let deleter = self.deleter.clone();
        let record = self.record.clone();
        let path = copy.path().to_path_buf();
        // Its own thread, no runtime: the runtime that dropped the check may be shutting down.
        let spawned = std::thread::Builder::new()
            .name("camerata-container-cleanup".to_string())
            .spawn(move || {
                let mut warnings = Vec::new();
                for removal in removals {
                    if let Err(why) = removal.wait() {
                        warnings.push(not_removed_warning(&why));
                    }
                }
                // The container has answered: nothing writes into the copy any more.
                let path = copy.path().to_path_buf();
                if let Err(e) = deleter(copy) {
                    warnings.push(delete_warning(&path, &e.to_string()));
                }
                if !warnings.is_empty() {
                    let mut guard = record.lock().unwrap_or_else(|p| p.into_inner());
                    guard
                        .get_or_insert_with(ContainerRunRecord::default)
                        .cleanup_warnings
                        .extend(warnings);
                }
            });
        if let Err(e) = spawned {
            // The closure (and the copy in it) is gone with the failed spawn, and deleted.
            tracing::warn!(
                path = %path.display(),
                error = %e,
                "a stopped container check could not start cleaning up; its copy was deleted \
                 without waiting for the container"
            );
        }
    }
}

/// The plain sentence for a copy that could not be fully deleted, logged as it is made.
pub(super) fn delete_warning(path: &Path, why: &str) -> String {
    let why = camerata_secrets::model_input::redact_for_model(why);
    tracing::warn!(
        path = %path.display(),
        error = %why,
        "the container check's copy of the worktree could not be fully deleted"
    );
    format!(
        "The copy of the worktree at `{}` could not be fully deleted ({why}); it holds the \
         client's code and what install wrote: delete it by hand.",
        path.display()
    )
}

/// The plain sentence for a container that could not be removed, logged as it is made.
fn not_removed_warning(why: &str) -> String {
    let why = camerata_secrets::model_input::redact_for_model(why);
    tracing::warn!(
        error = %why,
        "a stopped container check's container could not be removed"
    );
    format!(
        "A stopped step's container could not be removed ({why}): find it with `<container \
         command> ps --filter name=camerata-check-` and remove it with `rm -f`."
    )
}

/// Why the size watch stopped a phase.
pub(super) enum SizeStop {
    /// The copy held this many bytes, past the cap.
    Over(u64),
    /// The copy's size could not be read (fail closed: an unread size is never taken as small).
    Unreadable(String),
}

/// Measure the copy at `dir` every `poll` until it holds more than `cap` bytes or cannot be
/// measured. Never returns while the copy stays under the cap: the runner races it against the
/// phase.
pub(super) async fn watch_copy_size(dir: PathBuf, cap: u64, poll: Duration) -> SizeStop {
    loop {
        let measured = dir.clone();
        match tokio::task::spawn_blocking(move || dir_size(&measured)).await {
            Ok(Ok(size)) if size > cap => return SizeStop::Over(size),
            Ok(Ok(_)) => {}
            Ok(Err(e)) => return SizeStop::Unreadable(e.to_string()),
            Err(e) => return SizeStop::Unreadable(e.to_string()),
        }
        tokio::time::sleep(poll).await;
    }
}

#[cfg(test)]
#[path = "stop_tests.rs"]
mod tests;
