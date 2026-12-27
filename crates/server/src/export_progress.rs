//! Where the running exports are (#1715), so the screen that waits for one can say what it is
//! doing.
//!
//! The export tells [`Progress`] what it does; the route's [`ExportsRunning`] keeps the last word
//! of each export for as long as the export runs. Nothing here decides anything: an
//! export nobody listens to is the same export.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use camerata_api_types::export_progress::{ExportProgress, ExportStep};

type Listener = dyn Fn(ExportProgress) + Send + Sync;

/// Whom an export tells how far it is.
#[derive(Clone, Default)]
pub struct Progress(Option<Arc<Listener>>);

impl Progress {
    /// Nobody listens.
    pub fn none() -> Self {
        Self::default()
    }

    /// `listener` hears every step.
    pub fn to(listener: impl Fn(ExportProgress) + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(listener)))
    }

    /// `done` of `of` parts of `step` are done.
    pub fn at(&self, step: ExportStep, done: usize, of: usize) {
        if let Some(listener) = &self.0 {
            listener(ExportProgress { step, done, of });
        }
    }

    /// `done` of `of` checks of the package are done; `is_before_the_pdf` says which time.
    pub(crate) fn checked(&self, is_before_the_pdf: bool, done: usize, of: usize) {
        let step = if is_before_the_pdf {
            ExportStep::CheckingPackage
        } else {
            ExportStep::CheckingFinishedPackage
        };
        self.at(step, done, of);
    }
}

/// The exports that run now, by their numbers: the later one has the higher.
#[derive(Clone, Default)]
pub struct ExportsRunning(Arc<Mutex<BTreeMap<u64, Listed>>>);

/// One export on the list.
struct Listed {
    project: String,
    /// The saved inspection's own id.
    inspection: String,
    /// What the screen that started it calls it.
    name: Option<String>,
    at: ExportProgress,
}

/// One running export. It is no longer listed once this is dropped, however the export ends.
#[must_use]
pub struct RunningExport {
    all: ExportsRunning,
    number: u64,
}

impl ExportsRunning {
    /// An export of `inspection` begins; the screen that asked for it calls it `name`.
    pub fn begin(&self, project: &str, inspection: &str, name: Option<&str>) -> RunningExport {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let listed = Listed {
            project: project.to_string(),
            inspection: inspection.to_string(),
            name: name.map(str::to_string),
            at: ExportProgress::default(),
        };
        self.lock().insert(number, listed);
        RunningExport {
            all: self.clone(),
            number,
        }
    }

    /// Where the export `name` of `inspection` is, or its last begun one without a name; `None`
    /// when none runs.
    pub fn of(
        &self,
        project: &str,
        inspection: &str,
        name: Option<&str>,
    ) -> Option<ExportProgress> {
        self.lock()
            .values()
            .rev()
            .find(|e| {
                e.project == project
                    && e.inspection == inspection
                    && (name.is_none() || e.name.as_deref() == name)
            })
            .map(|e| e.at)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Listed>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Do the long `work` of an export here while the runtime's other tasks go on elsewhere, so that
/// whoever asks how far it is gets an answer. A runtime of one thread has no elsewhere.
pub fn beside_the_runtime<T>(work: impl FnOnce() -> T) -> T {
    use tokio::runtime::{Handle, RuntimeFlavor};
    let has_other_threads = Handle::try_current()
        .is_ok_and(|runtime| runtime.runtime_flavor() == RuntimeFlavor::MultiThread);
    if has_other_threads {
        tokio::task::block_in_place(work)
    } else {
        work()
    }
}

impl RunningExport {
    /// The listener that keeps this export's last word.
    pub fn progress(&self) -> Progress {
        let (all, number) = (self.all.clone(), self.number);
        Progress::to(move |now| {
            if let Some(export) = all.lock().get_mut(&number) {
                // Checks that end at the same moment can report out of order: never go back.
                if (now.step, now.done) >= (export.at.step, export.at.done) {
                    export.at = now;
                }
            }
        })
    }
}

impl Drop for RunningExport {
    fn drop(&mut self) {
        self.all.lock().remove(&self.number);
    }
}

#[cfg(test)]
mod route_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_export_says_where_it_is_and_an_ended_one_is_gone() {
        let all = ExportsRunning::default();
        assert_eq!(all.of("a", "one", None), None);
        let export = all.begin("a", "one", None);
        assert_eq!(all.of("a", "one", None), Some(ExportProgress::default()));
        assert_eq!(all.of("b", "one", None), None);
        assert_eq!(all.of("a", "an-earlier-one", None), None);
        let progress = export.progress();
        progress.at(ExportStep::CheckingPackage, 6, 14);
        progress.at(ExportStep::CheckingPackage, 5, 14);
        progress.at(ExportStep::WritingFiles, 9, 9);
        let at = all.of("a", "one", None).expect("it runs");
        assert_eq!(
            (at.step, at.done, at.of),
            (ExportStep::CheckingPackage, 6, 14)
        );
        drop(export);
        assert_eq!(all.of("a", "one", None), None);
        progress.at(ExportStep::MakingPdf, 0, 0);
        assert_eq!(all.of("a", "one", None), None, "a late word lists nothing");
    }

    /// The long work of an export waits here for a word of another task. On a server of one thread
    /// that task runs only when the work does not hold the thread.
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn the_long_work_leaves_the_servers_thread_to_the_others() {
        let (say, hear) = std::sync::mpsc::channel();
        let work = tokio::spawn(async move {
            tokio::spawn(async move { say.send(()) });
            beside_the_runtime(|| hear.recv_timeout(std::time::Duration::from_secs(20)))
        });
        assert_eq!(work.await.expect("it ran"), Ok(()));
    }

    /// Two windows export the same inspection: each hears of its own.
    #[test]
    fn two_exports_of_one_inspection_do_not_speak_for_each_other() {
        let all = ExportsRunning::default();
        let step = |name| all.of("a", "one", name).map(|at| at.step);
        let first = all.begin("a", "one", Some("first"));
        first.progress().at(ExportStep::CheckingPackage, 6, 14);
        let second = all.begin("a", "one", Some("second"));
        assert_eq!(step(Some("first")), Some(ExportStep::CheckingPackage));
        assert_eq!(step(Some("second")), Some(ExportStep::ReadingInspection));
        assert_eq!(
            step(None),
            step(Some("second")),
            "the last one without a name"
        );
        drop(second);
        assert_eq!(step(Some("second")), None);
        assert_eq!(step(Some("first")), Some(ExportStep::CheckingPackage));
        drop(first);
        assert_eq!(step(None), None);
    }
}
