//! A job's end, held until the job's body has let go of what it held (#942).
//!
//! The scan job's body ends by calling [`JobStore::finish`] or [`JobStore::fail`], on every way
//! out it has. What the body holds is let go only after that call, when its future ends: the run
//! store, which holds the run's lock and writes the end of its segment to `run.json` when it is
//! dropped, and the model seam and the run control that share it. A job that read done or failed
//! before that had "Run what remains" refused as busy ("being worked on right now"), and a test
//! that planned the resume at that instant failed now and then. So the job's runner holds the end
//! ([`JobStore::hold_end`]) while the body runs and applies it ([`JobStore::release_end`]) once
//! the body's future has ended: the job reads its end only after the run's lock is free. This
//! holds for every way out of the body, the ones added later included, and for a panic (the
//! panic guard's own `fail` is held the same way).
//!
//! The cockpit's Stop is held the same way (#947): [`JobStore::cancel`] marks a job whose body is
//! running "stopping" at the click, while the body is still on its way out (it cancels each live
//! batch at the provider with the run's lock held), and [`JobStore::release_end`] switches it to
//! "cancelled" once the lock is free.

#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
use std::sync::PoisonError;

use super::{JobState, JobStore, ScanReport};

/// The end a job's body asked for while its end was held.
#[derive(Debug, Clone)]
pub(super) enum HeldEnd {
    /// [`JobStore::finish`], with the report.
    Finish(Box<ScanReport>),
    /// [`JobStore::fail`], with the reason.
    Fail(String),
}

/// Called with the job's id and state the instant a job reads its end (done or failed).
#[cfg(test)]
pub(crate) type EndHook = Arc<dyn Fn(&str, &JobState) + Send + Sync>;

/// The hooks installed, each with the job store it watches (by the address of the store's jobs).
#[cfg(test)]
static END_HOOKS: Mutex<Vec<(usize, EndHook)>> = Mutex::new(Vec::new());

/// Removes the hooks of one job store when dropped.
#[cfg(test)]
pub(crate) struct EndHookGuard(usize);

#[cfg(test)]
impl Drop for EndHookGuard {
    fn drop(&mut self) {
        END_HOOKS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(key, _)| *key != self.0);
    }
}

impl JobStore {
    /// Hold the end of job `id` while its body runs: [`Self::finish`] and [`Self::fail`] keep it
    /// until [`Self::release_end`]. The last end asked for is the one applied, as it would have
    /// been had each been applied in turn.
    pub(crate) fn hold_end(&self, id: &str) {
        if let Some(meta) = self
            .job_meta
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(id)
        {
            meta.end_held = true;
        }
    }

    /// The body of job `id` has ended and let go of what it held: stop holding its end and apply
    /// the end it asked for, if any. A job the cockpit's Stop left reading "stopping" reads
    /// "cancelled" from here (#947): the run's lock is free now, so "Run what remains" can start.
    pub(crate) fn release_end(&self, id: &str) {
        let held = self
            .job_meta
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(id)
            .and_then(|meta| {
                meta.end_held = false;
                meta.held_end.take()
            });
        match held {
            Some(HeldEnd::Finish(report)) => self.finish(id, *report),
            Some(HeldEnd::Fail(message)) => self.fail(id, message),
            None => {}
        }
        // A stop asked while the body ran: the end it asked for was not applied (a stopping job
        // keeps no report and no failure), and the job reads its end now.
        if self.stopping_to_cancelled(id) {
            self.release_preview_corpus(id);
        }
    }

    /// `end` kept on job `id` when its end is held (`None` comes back); otherwise `end` comes back,
    /// to be applied now. A job the cockpit's Stop left reading `stopping` takes no end from its
    /// body: the stop ends it at [`Self::release_end`] (#947).
    pub(super) fn keep_if_held(&self, id: &str, end: HeldEnd) -> Option<HeldEnd> {
        let mut meta = self.job_meta.lock().unwrap_or_else(PoisonError::into_inner);
        // The status is read under the metadata lock, so a Stop that lands first leaves the job
        // reading stopping here and one that lands later finds the end held as before.
        let stopping = self.inner.lock().is_ok_and(|jobs| {
            jobs.get(id)
                .is_some_and(|j| j.status == super::job_status::STOPPING)
        });
        if stopping {
            return None;
        }
        match meta.get_mut(id) {
            Some(m) if m.end_held => {
                m.held_end = Some(end);
                None
            }
            _ => Some(end),
        }
    }

    /// Which job store this is: every clone of a store shares its jobs, so they share the key.
    #[cfg(test)]
    fn store_key(&self) -> usize {
        Arc::as_ptr(&self.inner).cast::<()>() as usize
    }

    /// Call `hook` each time a job of this store reads its end, until the guard is dropped. A test
    /// checks what is true at that instant (the run's lock let go) without racing for it.
    #[cfg(test)]
    pub(crate) fn on_end_for_tests(&self, hook: EndHook) -> EndHookGuard {
        let key = self.store_key();
        END_HOOKS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((key, hook));
        EndHookGuard(key)
    }

    /// The job `id` now reads its end: the tests' hooks see it. Called by [`Self::finish`] and
    /// [`Self::fail`] inside the job store's lock, in the same critical section that writes the
    /// end, so a reader that sees the end (a test polling the job's status) always finds every
    /// hook already run (#942: a test that read its hooks' record right after the status could
    /// miss the last entry). A hook must therefore never call the job store: its lock is held.
    pub(super) fn ended(&self, id: &str, job: &JobState) {
        #[cfg(test)]
        {
            let key = self.store_key();
            let hooks: Vec<EndHook> = END_HOOKS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .filter(|(k, _)| *k == key)
                .map(|(_, hook)| hook.clone())
                .collect();
            for hook in hooks {
                hook(id, job);
            }
        }
        #[cfg(not(test))]
        let _ = (id, job);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> ScanReport {
        ScanReport::gated(&["acme/api".to_string()])
    }

    #[test]
    fn a_held_finish_reads_running_until_the_end_is_released() {
        let store = JobStore::new();
        let id = store.create("scan", None);
        store.hold_end(&id);
        store.finish(&id, report());
        let job = store.get(&id).unwrap();
        assert_eq!(job.status, "running");
        assert!(job.report.is_none());
        store.release_end(&id);
        let job = store.get(&id).unwrap();
        assert_eq!(job.status, "done");
        assert!(job.report.is_some());
    }

    #[test]
    fn a_held_fail_reads_running_until_the_end_is_released() {
        let store = JobStore::new();
        let id = store.create("scan", None);
        store.hold_end(&id);
        store.fail(&id, "the tool could not be provisioned");
        assert_eq!(store.get(&id).unwrap().status, "running");
        store.release_end(&id);
        let job = store.get(&id).unwrap();
        assert_eq!(job.status, "failed");
        assert_eq!(
            job.message.as_deref(),
            Some("the tool could not be provisioned")
        );
    }

    /// The panic guard fails a job whose body panicked after it finished: the last end wins, as
    /// it did when each end was applied in turn.
    #[test]
    fn the_last_end_asked_for_is_the_one_applied() {
        let store = JobStore::new();
        let id = store.create("scan", None);
        store.hold_end(&id);
        store.finish(&id, report());
        store.fail(&id, "The scan crashed unexpectedly");
        store.release_end(&id);
        assert_eq!(store.get(&id).unwrap().status, "failed");
    }

    #[test]
    fn a_job_whose_end_is_not_held_reads_its_end_at_once() {
        let store = JobStore::new();
        let id = store.create("scan", None);
        store.finish(&id, report());
        assert_eq!(store.get(&id).unwrap().status, "done");
        // Releasing with nothing held changes nothing.
        store.release_end(&id);
        assert_eq!(store.get(&id).unwrap().status, "done");
    }

    /// #947: the cockpit's Stop on a job whose body runs reads "stopping" until the body has let
    /// go (its end released), then "cancelled"; an end the body asks for meanwhile never takes
    /// the stop back, and the job reads its end (the hook) only at the release.
    #[test]
    fn a_stop_reads_stopping_until_the_end_is_released_then_cancelled() {
        let store = JobStore::new();
        let id = store.create("scan", None);
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let _hook = {
            let seen = seen.clone();
            store.on_end_for_tests(Arc::new(move |_, job| {
                seen.lock().unwrap().push(job.status.clone());
            }))
        };
        store.hold_end(&id);
        store.cancel(&id);
        assert!(store.is_cancel_requested(&id));
        assert_eq!(store.get(&id).unwrap().status, "stopping");
        // A second click changes nothing.
        store.cancel(&id);
        assert_eq!(store.get(&id).unwrap().status, "stopping");
        store.finish(&id, report());
        let job = store.get(&id).unwrap();
        assert_eq!(job.status, "stopping");
        assert!(job.report.is_none());
        assert!(
            seen.lock().unwrap().is_empty(),
            "a stopping job has not ended"
        );
        store.release_end(&id);
        let job = store.get(&id).unwrap();
        assert_eq!(job.status, "cancelled");
        assert!(job.report.is_none(), "no report written onto a stopped job");
        assert_eq!(*seen.lock().unwrap(), vec!["cancelled".to_string()]);
    }

    /// A body that ends on the stop without asking for any end still switches the job to
    /// "cancelled" at the release, and a failure it asks for leaves no message.
    #[test]
    fn a_stopped_body_with_no_end_or_a_failure_reads_cancelled_at_the_release() {
        let store = JobStore::new();
        let quiet = store.create("scan", None);
        store.hold_end(&quiet);
        store.cancel(&quiet);
        store.release_end(&quiet);
        assert_eq!(store.get(&quiet).unwrap().status, "cancelled");

        let failing = store.create("scan", None);
        store.hold_end(&failing);
        store.cancel(&failing);
        store.fail(&failing, "the provider could not be reached");
        store.release_end(&failing);
        let job = store.get(&failing).unwrap();
        assert_eq!(job.status, "cancelled");
        assert!(job.message.is_none());
    }

    /// A Stop that lands after the body let go reads "cancelled" at once: nothing holds the run.
    #[test]
    fn a_stop_after_the_release_reads_cancelled_at_once() {
        let store = JobStore::new();
        let id = store.create("scan", None);
        store.hold_end(&id);
        store.release_end(&id);
        store.cancel(&id);
        assert_eq!(store.get(&id).unwrap().status, "cancelled");
    }

    /// A stopping job still counts as running for its project: its body holds the checkout until
    /// the stop is over, so deleting the source is refused and the job is not dropped as finished.
    #[test]
    fn a_stopping_job_is_live_for_its_project() {
        let store = JobStore::new();
        let id = store.create("scan", Some("proj-a".to_string()));
        store.hold_end(&id);
        store.cancel(&id);
        assert!(store.has_running_for_project("proj-a"));
        assert_eq!(store.remove_finished_for_project("proj-a"), 0);
        store.release_end(&id);
        assert!(!store.has_running_for_project("proj-a"));
        assert_eq!(store.remove_finished_for_project("proj-a"), 1);
    }

    /// The hook sees the job at the instant it reads its end, and only then.
    #[test]
    fn the_end_hook_sees_the_job_when_it_reads_its_end() {
        let store = JobStore::new();
        let id = store.create("scan", None);
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let _hook = {
            let seen = seen.clone();
            store.on_end_for_tests(Arc::new(move |_, job| {
                seen.lock().unwrap().push(job.status.clone());
            }))
        };
        store.hold_end(&id);
        store.finish(&id, report());
        assert!(
            seen.lock().unwrap().is_empty(),
            "a held end is not read yet"
        );
        store.release_end(&id);
        assert_eq!(*seen.lock().unwrap(), vec!["done".to_string()]);
    }

    /// #942: the hooks run inside the job store's lock, in the same critical section that writes
    /// the end, so no reader can see the end before every hook has run. A test that polled the
    /// status and then read its hook's record once found the last entry missing.
    #[test]
    fn the_end_hooks_run_before_any_reader_can_see_the_end() {
        for end in ["finish", "fail"] {
            let store = JobStore::new();
            let id = store.create("scan", None);
            let lock_held: Arc<Mutex<Vec<bool>>> = Arc::default();
            let _hook = {
                let lock_held = lock_held.clone();
                let watched = store.clone();
                store.on_end_for_tests(Arc::new(move |_, _| {
                    lock_held
                        .lock()
                        .unwrap()
                        .push(watched.inner.try_lock().is_err());
                }))
            };
            if end == "finish" {
                store.finish(&id, report());
            } else {
                store.fail(&id, "the tool could not be provisioned");
            }
            assert_eq!(
                *lock_held.lock().unwrap(),
                vec![true],
                "{end}: the hook ran once, while the end was still behind the store's lock"
            );
        }
    }
}
