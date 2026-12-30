//! The inspections this window started and has not seen the end of.
//!
//! An id alone says neither whose job it is nor where its report belongs. An [`AuditJob`] is the id
//! with its data folder and its project, and [`AuditJob::poll`] is the one place that says whether an answer is about it. [`AuditJobs`] keeps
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

    /// Why the job, which is over, has no result; `None` when it has one or the person stopped it.
    pub(in crate::cockpit) async fn why_no_result(&self) -> Option<String> {
        match self.poll().await {
            PollAnswer::Status(js) if js.job.status == "failed" => {
                let why = js.job.message.clone();
                Some(
                    why.unwrap_or_else(|| "it failed, and the server did not say why.".to_string()),
                )
            }
            PollAnswer::Unknown => Some(JOB_GONE_MESSAGE.to_string()),
            _ => None,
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

/// How long the start of an inspection waits for its answer. The server works the whole plan out
/// before it answers, which takes minutes on a very large repository; one that says nothing for
/// this long hangs.
pub(crate) const START_ANSWER_LIMIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// What the screen says once [`START_ANSWER_LIMIT`] is over. `buttons` are the ones to press for the
/// same start.
fn start_not_answered(buttons: &[&str]) -> String {
    let buttons = buttons.join("\" and then \"");
    format!(
        "the app's server did not answer for 10 minutes, so Camerata stopped waiting. Press \
         \"{buttons}\" again: if the inspection did start, it is shown then and no second one is \
         started."
    )
}

/// Send `request`, the start of an inspection by `buttons`: the one that was pressed, after the one
/// that has to bring it back on the screen. Start is off until this has its answer, so it never waits
/// longer than [`START_ANSWER_LIMIT`].
pub(crate) async fn start_sent(
    folder: &AppFolder,
    request: reqwest::RequestBuilder,
    buttons: &[&str],
) -> Result<reqwest::Response, String> {
    let answer = sent(folder, request);
    match tokio::time::timeout(START_ANSWER_LIMIT, answer).await {
        Ok(answer) => answer,
        Err(_) => {
            // The server may be gone: it is looked at before anything else is sent to it.
            crate::server_line::LINE.lost_a_request();
            Err(start_not_answered(buttons))
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    /// The Rescan card reads this when its run is over: a run that failed, or that the server does
    /// not know any more, is said with its reason, and no other one is called a failure.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn a_run_without_a_result_says_why_only_when_it_failed_or_is_gone() {
        use wiremock::{matchers::path, Mock, MockServer, ResponseTemplate};
        let job = |status: &str, project: &str, message: Option<&str>| {
            serde_json::json!({
                "job": { "status": status, "project_id": project, "message": message }
            })
        };
        let silent = "it failed, and the server did not say why.";
        for (answer, why) in [
            (
                job("failed", "p1", Some("The key is out.")),
                Some("The key is out."),
            ),
            (job("failed", "p1", None), Some(silent)),
            (job("done", "p1", Some("All parts ran.")), None),
            (job("cancelled", "p1", Some("You stopped it.")), None),
            (job("running", "p1", None), None),
            (
                job("failed", "p2", Some("Of another project.")),
                Some(JOB_GONE_MESSAGE),
            ),
            (serde_json::Value::Null, Some(JOB_GONE_MESSAGE)),
        ] {
            let server = MockServer::start().await;
            Mock::given(path("/api/onboard/audit/job/j1"))
                .respond_with(ResponseTemplate::new(200).set_body_json(&answer))
                .mount(&server)
                .await;
            let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
            let job = AuditJob::new(&AppFolder::default(), "p1", "j1");
            assert_eq!(job.why_no_result().await.as_deref(), why, "{answer}");
        }
    }

    /// An inspection costs money. While one of the project is being started no other one of it is
    /// sent, whichever button asks; a start of another project is.
    #[tokio::test(flavor = "current_thread")]
    async fn a_second_start_of_a_project_is_not_sent_while_the_first_waits() {
        let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
        let sent = Rc::<Cell<usize>>::default();
        let folder = AppFolder::default();
        let mut vdom = VirtualDom::new(|| rsx! {});
        vdom.rebuild_in_place();
        let (count, of) = (sent.clone(), folder.clone());
        vdom.in_scope(ScopeId::APP, || {
            let jobs = AuditJobs::default();
            spawn(async move {
                let start = |project: &str| {
                    let count = count.clone();
                    let send = move |_, project| async move {
                        count.set(count.get() + 1);
                        tokio::task::yield_now().await;
                        Ok::<_, NotStarted>(format!("job-{project}"))
                    };
                    jobs.begin(of.clone(), project.to_string(), send)
                };
                let answers = tokio::join!(start("p1"), start("p1"), start("p2"));
                tell.send(answers).expect("the test listens");
            });
        });
        let (first, second, other) = loop {
            tokio::select! {
                answers = told.recv() => break answers.expect("the answers"),
                _ = vdom.wait_for_work() => { vdom.render_immediate_to_vec(); }
            }
        };
        let job = |project: &str| {
            let id = format!("job-{project}");
            Ok(AuditJob::new(&folder, project, &id))
        };
        assert!(first == job("p1") && other == job("p2"));
        let refused = "an inspection of this project is being started.";
        assert!(second == Err(refused.to_string()));
        assert_eq!(sent.get(), 2);
    }

    /// A server that answers the window's first look and nothing after it. Each way to start an
    /// inspection stops waiting for it and says so, so Start does not stay off for good.
    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn a_start_does_not_wait_for_good_for_a_server_that_never_answers() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", server.local_addr().unwrap());
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut first, _) = server.accept().await.unwrap();
            let _ = first.read(&mut [0; 4096]).await.unwrap();
            let ok = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
            first.write_all(ok.as_bytes()).await.unwrap();
            drop(first);
            let mut open = Vec::new();
            while let Ok((stream, _)) = server.accept().await {
                open.push(stream);
            }
        });
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &at);
        let folder = &AppFolder::default();
        folder.learn(&at).await.unwrap();
        // From here the clock jumps to the next limit whenever nothing else happens.
        tokio::time::pause();
        let start = async {
            let started = audit_job_start(
                folder,
                "p1",
                &[],
                &[],
                "auto",
                true,
                false,
                true,
                true,
                None,
            );
            started.await.unwrap_err().why
        };
        let resume = async { resume_start(folder, "r1").await.unwrap_err().why };
        let rescan = async {
            let rescan = crate::source_ui::rescan_changes(folder, "p1", "me/a");
            rescan.await.unwrap_err().message
        };
        let of_card = async {
            let rescan = crate::source_ui::rescan_changes_with(folder, "p1", "me/a", true);
            rescan.await.unwrap_err().message
        };
        let approved = async {
            let resume = resume_start_at(folder, "r1", Some(9.0), "Approve and continue");
            resume.await.unwrap_err().why
        };
        let all = async {
            [
                // The panel with **Start inspection** closed at the press.
                (
                    "Inspect code against selected rules\" and then \"Start inspection",
                    start.await,
                ),
                ("Run what remains", resume.await),
                ("Rescan changes for me/a", rescan.await),
                ("Rescan changes", of_card.await),
                ("Approve and continue", approved.await),
            ]
        };
        let said = tokio::time::timeout(START_ANSWER_LIMIT * 10, all).await;
        for (button, why) in said.expect("every start stops waiting") {
            assert!(why.contains(&format!("Press \"{button}\" again:")), "{why}");
        }
    }
}
