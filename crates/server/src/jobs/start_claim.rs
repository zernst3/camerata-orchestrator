//! One inspection of a project at a time.
//!
//! An inspection costs money, and a start works its plan out before it answers, which takes a while
//! on a large repository. So the job is there from the first moment: [`JobStore::claim_start`] looks
//! for a job of the project that is not over and adds the new one under one lock, and of two starts
//! at the same moment the second always finds the first.
//!
//! The [`StartClaim`] goes with the start and then into the task that does the work. When it is
//! dropped (a refusal, an error, a request the app gave up on, a panic, a task that was ended) and
//! the job is not over, the job ends as failed. Nothing can leave a project taken.

use super::{JobState, JobStore};

/// The inspection of the project that is not over, for which another start was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AlreadyRunning {
    pub(crate) job_id: String,
}

impl AlreadyRunning {
    pub(crate) const SENTENCE: &'static str =
        "An inspection of this project is already running, so a second one was not started. Wait \
         for it to end, or stop it first.";
}

/// The right to run the one inspection of a project, and its job.
pub(crate) struct StartClaim {
    jobs: JobStore,
    job_id: String,
    project_id: Option<String>,
}

impl JobStore {
    /// Take `project_id` for a new inspection. Projects do not stand in each other's way, and an
    /// inspection with no project stands only in the way of another one.
    pub(crate) fn claim_start(
        &self,
        project_id: Option<String>,
    ) -> Result<StartClaim, AlreadyRunning> {
        let job_id = self.insert_job(|jobs| {
            let there = jobs
                .iter()
                .find(|(_, job)| job.status == "running" && job.project_id == project_id);
            match there {
                Some((id, _)) => Err(AlreadyRunning { job_id: id.clone() }),
                None => Ok(JobState::running(project_id.clone())),
            }
        })?;
        Ok(StartClaim {
            jobs: self.clone(),
            job_id,
            project_id,
        })
    }

    /// The inspection of `project_id` that is not over.
    pub(crate) fn running_job_of(&self, project_id: &str) -> Option<String> {
        let jobs = self.lock_jobs();
        let of_project = |job: &JobState| job.project_id.as_deref() == Some(project_id);
        jobs.iter()
            .find(|(_, job)| job.status == "running" && of_project(job))
            .map(|(id, _)| id.clone())
    }
}

impl StartClaim {
    pub(crate) fn job_id(&self) -> &str {
        &self.job_id
    }

    pub(crate) fn project_id(&self) -> Option<&str> {
        self.project_id.as_deref()
    }

    /// The start is refused: its job says why.
    pub(crate) fn refuse(self, why: impl Into<String>) -> String {
        self.jobs.fail(&self.job_id, why);
        self.job_id.clone()
    }
}

impl Drop for StartClaim {
    fn drop(&mut self) {
        // The body of a job that was ended from outside never let go of its end.
        self.jobs.release_end(&self.job_id);
        let is_over = |job: JobState| job.status != "running";
        if !self.jobs.get(&self.job_id).is_some_and(is_over) {
            self.jobs.fail(&self.job_id, NOT_FINISHED);
        }
    }
}

/// What the job of a dropped claim says.
const NOT_FINISHED: &str = "The inspection ended before it was done.";

#[cfg(test)]
mod tests {
    use super::*;

    fn status(jobs: &JobStore, id: &str) -> String {
        jobs.get(id).unwrap().status
    }

    #[test]
    fn a_project_is_taken_until_its_inspection_is_over() {
        let jobs = JobStore::new();
        let of = |project: &str| Some(project.to_string());
        let first = jobs.claim_start(of("a")).ok().unwrap();
        let there = AlreadyRunning {
            job_id: first.job_id().to_string(),
        };
        assert_eq!(jobs.claim_start(of("a")).err(), Some(there));
        // Another project and a start without a project are free.
        let other = jobs.claim_start(of("b")).ok().unwrap();
        let no_project = jobs.claim_start(None).ok().unwrap();
        assert!(jobs.claim_start(None).is_err());

        for (claim, project) in [(first, of("a")), (other, of("b")), (no_project, None)] {
            let id = claim.job_id().to_string();
            drop(claim);
            assert_eq!(status(&jobs, &id), "failed");
            assert!(jobs.claim_start(project).is_ok());
        }
    }

    #[test]
    fn a_panic_lets_go_of_the_project_also_while_the_end_is_held() {
        let jobs = JobStore::new();
        for held in [false, true] {
            let in_start = jobs.clone();
            let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let claim = in_start.claim_start(Some("a".into())).ok().unwrap();
                if held {
                    in_start.hold_end(claim.job_id());
                }
                panic!("the start panics");
            }));
            assert!(panicked.is_err());
            assert_eq!(jobs.running_job_of("a"), None);
        }
    }

    #[test]
    fn a_claim_leaves_an_end_as_it_is() {
        let jobs = JobStore::new();
        let claim = jobs.claim_start(Some("a".into())).ok().unwrap();
        let id = claim.job_id().to_string();
        jobs.cancel(&id);
        drop(claim);
        assert_eq!(status(&jobs, &id), "cancelled");

        let claim = jobs.claim_start(Some("a".into())).ok().unwrap();
        let id = claim.refuse("the plan is over the limit");
        let why = jobs.get(&id).unwrap().message;
        assert_eq!(why.as_deref(), Some("the plan is over the limit"));
    }
}
