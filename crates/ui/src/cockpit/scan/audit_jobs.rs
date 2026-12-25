//! The inspections this window started and has not seen the end of.
//!
//! Job ids count from `job-1` on every server, so an id alone says neither whose job it is nor where
//! its report belongs. An [`AuditJob`] is the id with its data folder and its project, and
//! [`AuditJob::poll`] is the one place that says whether an answer is about it. [`AuditJobs`] keeps
//! the jobs while other screens and other projects are open: a report is shown, and with that saved,
//! only by the results of the project that started the inspection.

use super::*;

/// An inspection that runs, or ran, as a job of the server.
#[derive(Clone, PartialEq)]
pub(crate) struct AuditJob {
    folder: AppFolder,
    /// Blank when no project was open.
    pub(crate) project: String,
    pub(crate) id: String,
}

/// What one poll of a job came back with.
pub(in crate::cockpit) enum PollAnswer {
    /// The job's state.
    Status(Box<JobStatusEnvelope>),
    /// The server of the job's folder does not know this job, or has another one under its id: it
    /// restarted, so the job is certainly not running.
    Unknown,
    /// No usable answer (no server, one on another folder, a bad status, a body that is not a job):
    /// the job may be fine.
    NoAnswer,
}

impl AuditJob {
    pub(crate) fn new(folder: &AppFolder, project: &str, id: &str) -> Self {
        Self {
            folder: folder.clone(),
            project: project.to_string(),
            id: id.to_string(),
        }
    }

    fn url(&self) -> String {
        format!("{}/api/onboard/audit/job/{}", crate::bff_base(), self.id)
    }

    /// Ask the server where the job stands.
    pub(in crate::cockpit) async fn poll(&self) -> PollAnswer {
        let request = HttpDecisions::client().get(self.url());
        let resp = match sent(&self.folder, request).await {
            Ok(resp) if resp.status().is_success() => resp,
            _ => return PollAnswer::NoAnswer,
        };
        match resp.json::<Option<JobStatusEnvelope>>().await {
            Ok(Some(env)) if env.job.project_id.as_deref().unwrap_or("") == self.project => {
                PollAnswer::Status(Box::new(env))
            }
            Ok(_) => PollAnswer::Unknown,
            Err(_) => PollAnswer::NoAnswer,
        }
    }

    /// Stop the job. `Err` says why no server did.
    pub(in crate::cockpit) async fn stop(&self) -> Result<(), String> {
        stopped(&self.folder, format!("{}/cancel", self.url())).await
    }
}

/// The jobs of this window, oldest first. One for the whole window, so that a job is still known
/// after its project was closed and opened again.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct AuditJobs(Signal<Vec<AuditJob>>);

impl Default for AuditJobs {
    fn default() -> Self {
        Self(Signal::new(Vec::new()))
    }
}

impl AuditJobs {
    pub(crate) fn all(&self) -> Vec<AuditJob> {
        self.0.read().clone()
    }

    /// The newest job of `project`; of any project while it is not known which one is open.
    pub(crate) fn of(&self, project: Option<&str>) -> Option<AuditJob> {
        let of = |job: &&AuditJob| project.is_none_or(|project| project == job.project);
        self.0.read().iter().rev().find(of).cloned()
    }

    pub(crate) fn keep(mut self, job: AuditJob) {
        if !self.0.peek().contains(&job) {
            self.0.write().push(job);
        }
    }

    /// `job` has ended and its report was taken.
    pub(crate) fn let_go(mut self, job: &AuditJob) {
        if self.0.peek().contains(job) {
            self.0.write().retain(|kept| kept != job);
        }
    }

    /// Start an inspection of `project` with the request `start` makes, which answers with the job's
    /// id. A screen that shows why nothing started must still be there for it; the job is kept
    /// either way.
    pub(in crate::cockpit) async fn begin<F>(
        self,
        folder: AppFolder,
        project: String,
        start: impl FnOnce(AppFolder, String) -> F + 'static,
    ) -> Result<AuditJob, String>
    where
        F: std::future::Future<Output = Result<String, String>> + 'static,
    {
        to_its_end(async move {
            let id = start(folder.clone(), project.clone()).await?;
            let job = AuditJob::new(&folder, &project, &id);
            self.keep(job.clone());
            Ok(job)
        })
        .await
    }
}

/// Run `start` to its end even when the screen that asked is left meanwhile: what it starts costs
/// money, so the window has to learn of it.
pub(crate) async fn to_its_end<T: 'static>(
    start: impl std::future::Future<Output = T> + 'static,
) -> T {
    let (tell, told) = tokio::sync::oneshot::channel();
    dioxus::core::spawn_forever(async move {
        // Nobody listens once the screen is left.
        let _ = tell.send(start.await);
    });
    match told.await {
        Ok(answer) => answer,
        // The window is closing.
        Err(_) => std::future::pending().await,
    }
}
