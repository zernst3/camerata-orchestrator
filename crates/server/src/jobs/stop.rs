//! The person's **Stop inspection**, as the job sees it.
//!
//! A stop lands at any moment, also while the job ends. One of the two comes first, and both sides
//! act on the same answer: a stop that comes first makes the job `cancelled`, and one that comes
//! after the work was done changes nothing, so the result is saved and shown.

use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use super::JobStore;

/// What a stop found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopped {
    /// The job is stopped, by this stop or by one before it.
    Yes,
    /// Too late: the job is over, or its work is done and the result is being saved.
    WasOver,
    /// There is no such job.
    NoSuchJob,
}

impl JobStore {
    /// Stop a job: set the cancel flag and update the job status to `"cancelled"`. A job that has
    /// its result, or saves it right now, keeps it.
    pub(crate) fn cancel(&self, id: &str) -> Stopped {
        let mut jobs = self.lock_jobs();
        let Some(job) = jobs.get_mut(id) else {
            return Stopped::NoSuchJob;
        };
        match job.status.as_str() {
            "cancelled" => return Stopped::Yes,
            "running" => {}
            _ => return Stopped::WasOver,
        }
        let mut metas = self.job_meta.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(meta) = metas.get_mut(id) {
            if meta.saving || meta.held_end.is_some() {
                return Stopped::WasOver;
            }
            meta.cancel_requested.store(true, Ordering::SeqCst);
        }
        job.status = "cancelled".to_string();
        drop(metas);
        drop(jobs);
        self.release_preview_corpus(id);
        Stopped::Yes
    }

    /// The work of job `id` is done and what is left is to save its result: from here on a stop
    /// comes too late. `false` when one came before.
    pub(crate) fn close_to_stops(&self, id: &str) -> bool {
        let jobs = self.lock_jobs();
        if jobs.get(id).is_none_or(|job| job.status == "cancelled") {
            return false;
        }
        let mut metas = self.job_meta.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(meta) = metas.get_mut(id) else {
            return false;
        };
        let stopped = meta.cancel_requested.load(Ordering::SeqCst);
        meta.saving = !stopped;
        !stopped
    }
}

/// A short text no other start of the server has. The ids of the jobs hold it, so a window that was
/// open before a restart never finds another job under the id it knows.
pub(super) fn store_mark() -> Arc<str> {
    let mut mark = [0u8; 4];
    if getrandom::getrandom(&mut mark).is_err() {
        // No random source: two starts of the server are never at the same moment.
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        mark = since.unwrap_or_default().as_millis().to_be_bytes()[12..]
            .try_into()
            .unwrap_or(mark);
    }
    format!("{:08x}", u32::from_be_bytes(mark)).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::ScanReport;

    fn report() -> ScanReport {
        ScanReport::gated(&["acme/api".to_string()])
    }

    fn status(jobs: &JobStore, id: &str) -> String {
        jobs.get(id).unwrap().status
    }

    #[test]
    fn a_stop_that_comes_after_the_end_leaves_the_end_as_it_is() {
        let jobs = JobStore::new();
        let done = jobs.create("scan", None);
        jobs.finish(&done, report());
        let failed = jobs.create("scan", None);
        jobs.fail(&failed, "the key is missing");
        for id in [&done, &failed] {
            assert_eq!(jobs.cancel(id), Stopped::WasOver);
            assert!(!jobs.is_cancel_requested(id));
        }
        assert_eq!(status(&jobs, &done), "done");
        assert!(jobs.get(&done).unwrap().report.is_some());
        assert_eq!(status(&jobs, &failed), "failed");
        let why = jobs.get(&failed).unwrap().message;
        assert_eq!(why.as_deref(), Some("the key is missing"));
    }

    /// The report is there and the job only waits for its body to let go.
    #[test]
    fn a_stop_leaves_an_end_that_is_held_as_it_is() {
        let jobs = JobStore::new();
        let id = jobs.create("scan", None);
        jobs.hold_end(&id);
        jobs.finish(&id, report());
        assert_eq!(jobs.cancel(&id), Stopped::WasOver);
        jobs.release_end(&id);
        assert_eq!(status(&jobs, &id), "done");
    }

    #[test]
    fn a_stop_and_the_save_of_the_result_agree_on_which_came_first() {
        let jobs = JobStore::new();
        let first = jobs.create("scan", None);
        assert_eq!(jobs.cancel(&first), Stopped::Yes);
        assert_eq!(jobs.cancel(&first), Stopped::Yes, "a second press");
        assert!(!jobs.close_to_stops(&first));

        let late = jobs.create("scan", None);
        assert!(jobs.close_to_stops(&late));
        assert_eq!(jobs.cancel(&late), Stopped::WasOver);
        assert!(!jobs.is_cancel_requested(&late));
        jobs.finish(&late, report());
        assert_eq!(status(&jobs, &late), "done");
        assert_eq!(jobs.cancel("job-0"), Stopped::NoSuchJob);
    }

    /// Deleting the source or the project takes stopped jobs away, also while the plan of one is
    /// still made. What works for it must see that it was stopped.
    #[test]
    fn a_job_that_was_stopped_and_removed_still_counts_as_stopped() {
        let jobs = JobStore::new();
        let id = jobs.create("scan", Some("a".to_string()));
        jobs.cancel(&id);
        assert_eq!(jobs.remove_finished_for_project("a"), 1);
        assert!(jobs.is_cancel_requested(&id));
        assert!(!jobs.close_to_stops(&id));
    }

    #[test]
    fn a_job_of_another_start_of_the_server_never_has_the_same_id() {
        let (before, after) = (JobStore::new(), JobStore::new());
        let ids = [&before, &before, &after, &after].map(|jobs| jobs.create("scan", None));
        let all: std::collections::HashSet<&String> = ids.iter().collect();
        assert_eq!(all.len(), 4, "{ids:?}");
        assert_eq!(after.cancel(&ids[0]), Stopped::NoSuchJob);
    }
}
