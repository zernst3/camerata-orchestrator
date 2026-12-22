//! The clones in flight, in memory only (#1186).
//!
//! Nothing here is saved. A clone is listed while it runs; when it ends, the first read that sees
//! the end returns it and drops it. An ended clone nobody read is dropped after ten minutes, at
//! the next call. A restart forgets every clone, which is right: the clone's own working folder is
//! removed when the process stops it, and the screen shows nothing to resume.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::clone::{CloneError, Cloned};
use super::progress::CloneProgress;

/// How long an ended clone that nobody read is kept.
const KEEP_ENDED: Duration = Duration::from_secs(600);

enum State {
    Running,
    Done(Cloned),
    Failed(CloneError),
}

struct Entry {
    repo: String,
    progress: CloneProgress,
    state: State,
    ended_at: Option<Instant>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    entries: HashMap<String, Entry>,
}

/// The store. Cloning it shares it.
#[derive(Clone, Default)]
pub struct CloneJobs {
    inner: Arc<Mutex<Inner>>,
}

impl CloneJobs {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// List a clone of `repo` as running. `None` when `repo` is already being cloned.
    pub fn start(&self, repo: &str, progress: CloneProgress) -> Option<String> {
        let mut inner = self.lock();
        inner
            .entries
            .retain(|_, e| e.ended_at.is_none_or(|at| at.elapsed() < KEEP_ENDED));
        if inner
            .entries
            .values()
            .any(|e| matches!(e.state, State::Running) && e.repo.eq_ignore_ascii_case(repo))
        {
            return None;
        }
        inner.next += 1;
        let id = format!("clone-{}", inner.next);
        inner.entries.insert(
            id.clone(),
            Entry {
                repo: repo.to_string(),
                progress,
                state: State::Running,
                ended_at: None,
            },
        );
        Some(id)
    }

    /// Record how the clone `id` ended.
    pub fn finish(&self, id: &str, result: Result<Cloned, CloneError>) {
        if let Some(entry) = self.lock().entries.get_mut(id) {
            entry.state = match result {
                Ok(cloned) => State::Done(cloned),
                Err(error) => State::Failed(error),
            };
            entry.ended_at = Some(Instant::now());
        }
    }

    /// What the screen shows for `id`, or `None` when there is no such clone (never started, or
    /// its end was already read). A clone that has ended is dropped by this read.
    pub fn read(&self, id: &str) -> Option<Value> {
        let mut inner = self.lock();
        let entry = inner.entries.get(id)?;
        let snapshot = entry.progress.snapshot();
        let view = match &entry.state {
            State::Running => json!({
                "state": "running",
                "repo": entry.repo,
                "stage": snapshot.stage,
                "label": snapshot.stage.label(),
                "done": snapshot.done,
                "total": snapshot.total,
            }),
            State::Done(cloned) => json!({
                "state": "done",
                "repo": cloned.repo,
                "path": cloned.path.to_string_lossy(),
                "branch": cloned.branch,
            }),
            State::Failed(error) => json!({
                "state": "failed",
                "repo": entry.repo,
                "code": error.code(),
                "error": error.message(),
            }),
        };
        if entry.ended_at.is_some() {
            inner.entries.remove(id);
        }
        Some(view)
    }
}
