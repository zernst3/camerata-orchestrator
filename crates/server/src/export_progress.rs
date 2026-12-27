//! Where the running exports are (#1715), so the screen that waits for one can say what it is
//! doing.
//!
//! The export tells [`Progress`] what it does; the route's [`ExportsRunning`] keeps the last word
//! of each project's export for as long as the export runs. Nothing here decides anything: an
//! export nobody listens to is the same export.

use std::collections::HashMap;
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

/// The exports that run now, by project and inspection: the export's own number and where it is.
#[derive(Clone, Default)]
pub struct ExportsRunning(Arc<Mutex<HashMap<Exported, (u64, ExportProgress)>>>);

/// The project and the inspection of an export, as its request named them; no inspection is the
/// latest.
type Exported = (String, Option<String>);

/// One running export. It is no longer listed once this is dropped, however the export ends.
#[must_use]
pub struct RunningExport {
    all: ExportsRunning,
    what: Exported,
    number: u64,
}

impl ExportsRunning {
    /// An export begins. A second one of the same inspection takes the first one's place, and the
    /// first one's end does not take the second off the list.
    pub fn begin(&self, project_id: &str, inspection: Option<&str>) -> RunningExport {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let what = exported(project_id, inspection);
        self.lock()
            .insert(what.clone(), (number, ExportProgress::default()));
        RunningExport {
            all: self.clone(),
            what,
            number,
        }
    }

    /// Where the export of `inspection` is; `None` when none runs.
    pub fn of(&self, project_id: &str, inspection: Option<&str>) -> Option<ExportProgress> {
        let what = exported(project_id, inspection);
        self.lock().get(&what).map(|(_, at)| *at)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Exported, (u64, ExportProgress)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn exported(project_id: &str, inspection: Option<&str>) -> Exported {
    (project_id.to_string(), inspection.map(str::to_string))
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
        let (all, what, number) = (self.all.clone(), self.what.clone(), self.number);
        Progress::to(move |now| {
            if let Some((running, at)) = all.lock().get_mut(&what) {
                // Checks that end at the same moment can report out of order: never go back.
                let is_forward = (now.step, now.done) >= (at.step, at.done);
                if *running == number && is_forward {
                    *at = now;
                }
            }
        })
    }
}

impl Drop for RunningExport {
    fn drop(&mut self) {
        let mut all = self.all.lock();
        if all.get(&self.what).is_some_and(|(n, _)| *n == self.number) {
            all.remove(&self.what);
        }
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
        assert_eq!(all.of("a", None), None);
        let export = all.begin("a", None);
        assert_eq!(all.of("a", None), Some(ExportProgress::default()));
        assert_eq!(all.of("b", None), None);
        assert_eq!(all.of("a", Some("an-earlier-one")), None);
        let progress = export.progress();
        progress.at(ExportStep::CheckingPackage, 6, 14);
        progress.at(ExportStep::CheckingPackage, 5, 14);
        progress.at(ExportStep::WritingFiles, 9, 9);
        let at = all.of("a", None).expect("it runs");
        assert_eq!(
            (at.step, at.done, at.of),
            (ExportStep::CheckingPackage, 6, 14)
        );
        drop(export);
        assert_eq!(all.of("a", None), None);
        progress.at(ExportStep::MakingPdf, 0, 0);
        assert_eq!(all.of("a", None), None, "a late word lists nothing");
    }

    #[test]
    fn an_older_export_neither_speaks_for_a_newer_one_nor_ends_it() {
        let all = ExportsRunning::default();
        let first = all.begin("a", None);
        let second = all.begin("a", None);
        first.progress().at(ExportStep::MakingPdf, 0, 0);
        drop(first);
        assert_eq!(all.of("a", None), Some(ExportProgress::default()));
        drop(second);
        assert_eq!(all.of("a", None), None);
    }
}
