//! What the operator sees while a clone runs: a stage and, when git knows it, how far along.
//!
//! gitoxide reports through the `NestedProgress` traits. [`CloneProgress`] implements them over
//! one shared status, which the route reads on every poll. The text never comes from git: the
//! stage is one of five fixed labels, so no URL, path or message from the remote can reach the
//! screen through progress.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use gix::progress::{Count, Id, MessageLevel, NestedProgress, Progress, Step, StepShared, Unit};
use serde::Serialize;

/// Where a clone is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Waiting for GitHub to answer.
    Contacting,
    /// Receiving the repository's files and history.
    Downloading,
    /// Unpacking what was received.
    Unpacking,
    /// Writing the files into the folder.
    CheckingOut,
    /// Putting the folder in its place.
    Finishing,
}

impl Stage {
    /// The line the operator reads.
    pub fn label(self) -> &'static str {
        match self {
            Self::Contacting => "Contacting GitHub",
            Self::Downloading => "Downloading the repository",
            Self::Unpacking => "Unpacking",
            Self::CheckingOut => "Writing the files",
            Self::Finishing => "Finishing",
        }
    }

    /// The stage a gitoxide task name stands for, or `None` for one that changes nothing the
    /// operator would notice.
    fn from_task(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if name.contains("read pack") || name.contains("receiv") || name.contains("download") {
            Some(Self::Downloading)
        } else if name.contains("resolve")
            || name.contains("index")
            || name.contains("decode")
            || name.contains("verify")
        {
            Some(Self::Unpacking)
        } else if name.contains("checkout") || name.contains("files") {
            Some(Self::CheckingOut)
        } else {
            None
        }
    }
}

/// A reading of the progress at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ProgressSnapshot {
    pub stage: Stage,
    /// Items done in this stage (objects, files).
    pub done: usize,
    /// Items in this stage when git said how many, else `None` (shown as no percentage).
    pub total: Option<usize>,
}

struct Shared {
    stage: Mutex<Stage>,
    /// Every stage entered, in order, once each time it changes (what a test reads to show the
    /// clone went through the stages, which a poll could miss on a small repository).
    seen: Mutex<Vec<Stage>>,
    done: AtomicUsize,
    /// 0 when unknown.
    total: AtomicUsize,
    /// Which task writes `done` and `total`: the newest one. An older task still running
    /// (gitoxide resolves deltas on several threads) must not overwrite the newer one's count.
    current: AtomicU64,
    next_task: AtomicU64,
}

/// The progress of one clone, readable from any thread. Cloning it shares the status.
#[derive(Clone)]
pub struct CloneProgress {
    shared: Arc<Shared>,
}

impl Default for CloneProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl CloneProgress {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                stage: Mutex::new(Stage::Contacting),
                seen: Mutex::new(vec![Stage::Contacting]),
                done: AtomicUsize::new(0),
                total: AtomicUsize::new(0),
                current: AtomicU64::new(0),
                next_task: AtomicU64::new(1),
            }),
        }
    }

    fn stage_lock(&self) -> MutexGuard<'_, Stage> {
        self.shared
            .stage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Move to `stage`, with no count.
    pub fn enter(&self, stage: Stage) {
        *self.stage_lock() = stage;
        let mut seen = self
            .shared
            .seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if seen.last() != Some(&stage) {
            seen.push(stage);
        }
        drop(seen);
        self.shared.done.store(0, Ordering::Relaxed);
        self.shared.total.store(0, Ordering::Relaxed);
        self.shared.current.store(0, Ordering::Relaxed);
    }

    /// Every stage the clone has been in, in order.
    pub fn stages_seen(&self) -> Vec<Stage> {
        self.shared
            .seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn snapshot(&self) -> ProgressSnapshot {
        let total = self.shared.total.load(Ordering::Relaxed);
        ProgressSnapshot {
            stage: *self.stage_lock(),
            done: self.shared.done.load(Ordering::Relaxed),
            total: (total > 0).then_some(total),
        }
    }

    /// The root handed to gitoxide.
    pub fn root(&self) -> Task {
        Task::new(self.clone(), String::new(), 0)
    }
}

/// One task gitoxide reports on (the root or a child of it).
pub struct Task {
    progress: CloneProgress,
    name: String,
    id: u64,
    counter: StepShared,
}

impl Task {
    fn new(progress: CloneProgress, name: String, id: u64) -> Self {
        Self {
            progress,
            name,
            id,
            counter: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn is_current(&self) -> bool {
        self.id != 0 && self.progress.shared.current.load(Ordering::Relaxed) == self.id
    }
}

impl Count for Task {
    fn set(&self, step: Step) {
        self.counter.store(step, Ordering::Relaxed);
        if self.is_current() {
            self.progress.shared.done.store(step, Ordering::Relaxed);
        }
    }

    fn step(&self) -> Step {
        self.counter.load(Ordering::Relaxed)
    }

    fn inc_by(&self, step: Step) {
        let now = self.counter.fetch_add(step, Ordering::Relaxed) + step;
        if self.is_current() {
            self.progress.shared.done.store(now, Ordering::Relaxed);
        }
    }

    fn counter(&self) -> StepShared {
        Arc::clone(&self.counter)
    }
}

impl Progress for Task {
    fn init(&mut self, max: Option<Step>, _unit: Option<Unit>) {
        self.set_max(max);
    }

    fn set_max(&mut self, max: Option<Step>) -> Option<Step> {
        if self.is_current() {
            let old = self
                .progress
                .shared
                .total
                .swap(max.unwrap_or(0), Ordering::Relaxed);
            return (old > 0).then_some(old);
        }
        None
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
    }

    fn name(&self) -> Option<String> {
        (!self.name.is_empty()).then(|| self.name.clone())
    }

    fn id(&self) -> Id {
        gix::progress::UNKNOWN
    }

    // Git's own messages are dropped: they can carry the remote's text.
    fn message(&self, _level: MessageLevel, _message: String) {}
}

impl NestedProgress for Task {
    type SubProgress = Self;

    fn add_child(&mut self, name: impl Into<String>) -> Self::SubProgress {
        let name = name.into();
        let id = self
            .progress
            .shared
            .next_task
            .fetch_add(1, Ordering::Relaxed);
        if let Some(stage) = Stage::from_task(&name) {
            // A new stage starts its count from nothing; a task the operator would not tell
            // apart from the last one keeps the count it has.
            if *self.progress.stage_lock() != stage {
                self.progress.enter(stage);
            }
            self.progress.shared.done.store(0, Ordering::Relaxed);
            self.progress.shared.total.store(0, Ordering::Relaxed);
            self.progress.shared.current.store(id, Ordering::Relaxed);
        }
        Task::new(self.progress.clone(), name, id)
    }

    fn add_child_with_id(&mut self, name: impl Into<String>, _id: Id) -> Self::SubProgress {
        self.add_child(name)
    }
}
