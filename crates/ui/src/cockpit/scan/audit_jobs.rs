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

    /// Stop the job, and never the one another project has under its id by now. `Err` says why no
    /// server did.
    pub(in crate::cockpit) async fn stop(&self) -> Result<(), String> {
        let of = [("project_id", &self.project)];
        let url = reqwest::Url::parse_with_params(&format!("{}/cancel", self.url()), of);
        stopped(&self.folder, url.map_err(|e| e.to_string())?.into()).await
    }
}

/// Why an inspection was not started.
#[derive(Debug)]
pub(in crate::cockpit) struct NotStarted {
    pub(in crate::cockpit) why: String,
    /// The project's inspection that is there already.
    there: Option<String>,
}

impl NotStarted {
    /// The reason in the server's `answer`, or `otherwise`.
    pub(in crate::cockpit) fn answered(answer: &serde_json::Value, otherwise: &str) -> Self {
        let why = crate::server_line::refusal(answer).unwrap_or(otherwise);
        Self {
            why: why.to_string(),
            there: answer["running_job"].as_str().map(str::to_string),
        }
    }
}

impl From<String> for NotStarted {
    fn from(why: String) -> Self {
        Self { why, there: None }
    }
}

/// The jobs of this window, oldest first. One for the whole window, so that a job is still known
/// after its project was closed and opened again.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct AuditJobs {
    kept: Signal<Vec<AuditJob>>,
    /// The projects with a start that waits for its answer: such an inspection costs money as well,
    /// and it has no id yet.
    starting: Signal<Vec<String>>,
}

impl Default for AuditJobs {
    fn default() -> Self {
        Self {
            kept: Signal::new(Vec::new()),
            starting: Signal::new(Vec::new()),
        }
    }
}

impl AuditJobs {
    pub(crate) fn all(&self) -> Vec<AuditJob> {
        self.kept.read().clone()
    }

    /// The newest job of `project`; of any project while it is not known which one is open.
    pub(crate) fn of(&self, project: Option<&str>) -> Option<AuditJob> {
        let of = |job: &&AuditJob| project.is_none_or(|project| project == job.project);
        self.kept.read().iter().rev().find(of).cloned()
    }

    /// Whether a start for `project` waits for its answer; for any project while it is not known
    /// which one is open.
    pub(crate) fn is_starting(&self, project: Option<&str>) -> bool {
        let of = |starting: &String| project.is_none_or(|project| project == starting);
        self.starting.read().iter().any(of)
    }

    /// Whether `project` has an inspection that runs or is being started: no other one may start.
    pub(crate) fn busy(&self, project: Option<&str>) -> bool {
        self.is_starting(project) || self.of(project).is_some()
    }

    /// Run `start`, the start of an inspection of `project`, to its end, whichever screen is open
    /// by then. Until it has its answer the project is [`Self::busy`].
    pub(crate) async fn starting<T: 'static>(
        mut self,
        project: String,
        start: impl std::future::Future<Output = T> + 'static,
    ) -> T {
        self.starting.write().push(project.clone());
        to_its_end(async move {
            let answer = start.await;
            let at = self.starting.peek().iter().position(|p| *p == project);
            if let Some(at) = at {
                self.starting.write().remove(at);
            }
            answer
        })
        .await
    }

    pub(crate) fn keep(mut self, job: AuditJob) {
        if !self.kept.peek().contains(&job) {
            self.kept.write().push(job);
        }
    }

    /// `job` has ended and its report was taken.
    pub(crate) fn let_go(mut self, job: &AuditJob) {
        if self.kept.peek().contains(job) {
            self.kept.write().retain(|kept| kept != job);
        }
    }

    /// Start an inspection of `project` with the request `start` makes, which answers with the job's
    /// id. A screen that shows why nothing started must still be there for it; the job is kept
    /// either way, and so is the inspection because of which the server refused.
    pub(in crate::cockpit) async fn begin<F>(
        self,
        folder: AppFolder,
        project: String,
        start: impl FnOnce(AppFolder, String) -> F + 'static,
    ) -> Result<AuditJob, String>
    where
        F: std::future::Future<Output = Result<String, NotStarted>> + 'static,
    {
        if self.is_starting(Some(&project)) {
            return Err("an inspection of this project is being started.".to_string());
        }
        self.starting(project.clone(), async move {
            let job = |id: &str| AuditJob::new(&folder, &project, id);
            match start(folder.clone(), project.clone()).await {
                Ok(id) => {
                    self.keep(job(&id));
                    Ok(job(&id))
                }
                Err(refused) => {
                    if let Some(id) = &refused.there {
                        self.keep(job(id));
                    }
                    Err(refused.why)
                }
            }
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
