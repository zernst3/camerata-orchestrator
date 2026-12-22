//! The inspection's run, held above the screens (#1513, story S5 of #1178).
//!
//! A running inspection keeps running and keeps reporting while the operator is on another
//! screen, so its state and its one poll loop cannot belong to the results screen: a task and a
//! signal end with the component that made them. [`RunSession`] is made once by the cockpit
//! ([`use_run_session`]) and every task it starts belongs to the cockpit's scope.
//!
//! What a screen shows still follows the scan: [`RunSession::show_scan`] starts clean for another
//! scan and keeps everything for the same one.

use super::*;
use camerata_api_types::cost_checkpoint::CostCheckpoint;
use camerata_ui_core::run_status::{run_status, RunFacts, RunStatus};
use camerata_ui_core::scan::inspection_run::ChecksToRun;
use camerata_ui_core::scan::DEFAULT_SPEND_LIMIT_TEXT;
use dioxus::dioxus_core::{current_scope_id, Runtime, ScopeId};

/// Which scan's results the run belongs to.
#[derive(Clone, PartialEq, Eq)]
enum Shown {
    /// No scan yet.
    Nothing,
    /// A run is going with no results screen for it: the next one takes it over.
    NextScan,
    /// The scan with this key.
    Scan(String),
}

/// The run's state, its choices and its poll. `Copy`: every field is a signal of the owner.
#[derive(Clone, Copy)]
pub(in crate::cockpit) struct RunSession {
    /// The scope that made it: its tasks live there.
    owner: ScopeId,
    pub(super) loading: crate::loading::LoadingCount,
    /// The Rules screen's band for a refused start's file: a later start clears it too.
    rule_file_focus: Option<RuleFileFocus>,
    /// The scan on screen, app scope. `None` once it is discarded or finished.
    scan: Option<Signal<Option<ScanReportView>>>,
    shown: Signal<Shown>,

    /// The job in flight (app scope). Kept after contact is lost, so the job can be picked up.
    pub job: Signal<Option<String>>,
    /// The job the poll loop follows; a loop that finds another one here ends.
    pub(super) polling: Signal<Option<String>>,
    /// The inspection's report.
    pub report: Signal<Option<ScanReportView>>,
    /// How many times a run set or cleared the report, and the last of them the saved draft holds.
    report_rev: Signal<u32>,
    saved_rev: Signal<u32>,
    pub running: Signal<bool>,
    /// Parts done, parts in all, findings so far, parts not run.
    pub progress: Signal<Option<(usize, usize, usize, usize)>>,
    /// The deterministic pass (floor and preview tools).
    pub det_progress: Signal<Option<DetProgressView>>,
    pub idle_ms: Signal<Option<u128>>,
    /// The run's cost checkpoint, kept after the job ends: the pause it stopped on.
    pub checkpoint: Signal<Option<CostCheckpoint>>,
    pub approve_step: Signal<ApproveStep>,
    /// Why the last start or job failed, and the rule file it names (#816).
    pub failure: Signal<Option<String>>,
    pub failure_file: Signal<Option<RuleFileProblemView>>,
    /// The failure is about what was typed in the run block: no run was asked for.
    not_asked_for: Signal<bool>,

    // The run choices.
    pub checks: Signal<ChecksToRun>,
    pub run_mode: Signal<String>,
    pub full_run: Signal<bool>,
    pub spend_limit: Signal<String>,
    pub deep: Signal<bool>,
}

/// What identifies a scan: another repo set or another number of proposed rules is another scan.
pub(in crate::cockpit) fn scan_key(report: &ScanReportView) -> String {
    format!("{}|{}", report.repos.join(","), report.proposed_rules.len())
}

/// The run session: the cockpit's, or one of this component's own when nothing above provides one
/// (a screen mounted alone). The component that makes it also watches for a job another part of
/// the app started and for the scan going away.
pub(in crate::cockpit) fn use_run_session() -> RunSession {
    let (session, mine) = use_hook(|| match try_consume_context::<RunSession>() {
        Some(session) => (session, false),
        None => (provide_context(RunSession::new()), true),
    });
    use_effect(move || {
        if mine {
            session.follow_a_job_started_elsewhere();
        }
    });
    let mut had_scan = use_hook(|| CopyValue::new(false));
    use_effect(move || {
        if !mine {
            return;
        }
        let has_scan = session.scan.is_some_and(|s| s.read().is_some());
        if had_scan() && !has_scan {
            session.forget_scan();
        }
        had_scan.set(has_scan);
    });
    session
}

impl RunSession {
    fn new() -> Self {
        Self {
            owner: current_scope_id(),
            // Read here, in a render: resolving it inside a task is not reliable (see `poll_job`).
            loading: consume_context(),
            rule_file_focus: try_consume_context(),
            scan: try_consume_context(),
            shown: Signal::new(Shown::Nothing),
            job: consume_context(),
            polling: Signal::new(None),
            report: Signal::new(None),
            report_rev: Signal::new(0),
            saved_rev: Signal::new(0),
            running: Signal::new(false),
            progress: Signal::new(None),
            det_progress: Signal::new(None),
            idle_ms: Signal::new(None),
            checkpoint: Signal::new(None),
            approve_step: Signal::new(ApproveStep::default()),
            failure: Signal::new(None),
            failure_file: Signal::new(None),
            not_asked_for: Signal::new(false),
            checks: Signal::new(ChecksToRun::All),
            run_mode: Signal::new("auto".to_string()),
            full_run: Signal::new(false),
            spend_limit: Signal::new(DEFAULT_SPEND_LIMIT_TEXT.to_string()),
            deep: Signal::new(false),
        }
    }

    /// Run a task in the owner's scope: it goes on when the screen that started it goes.
    fn spawn(self, task: impl std::future::Future<Output = ()> + 'static) {
        Runtime::current().in_scope(self.owner, || {
            dioxus::prelude::spawn(task);
        });
    }

    // ── What the screen shows ─────────────────────────────────────────────────────────────

    /// A results screen for this scan came up. The same scan finds everything as it was, and so
    /// does the first screen after a run began without one; another scan starts clean, unless a
    /// run is going. A job nothing polls (contact with it was lost) is picked up again.
    pub fn show_scan(mut self, report: &ScanReportView) {
        let key = scan_key(report);
        let keeps = match &*self.shown.peek() {
            Shown::Scan(k) => *k == key,
            Shown::NextScan => true,
            Shown::Nothing => false,
        };
        if !keeps {
            if !*self.running.peek() {
                self.clear();
            }
            self.checks.set(ChecksToRun::All);
            self.run_mode.set(recommend_scan_mode(report));
            self.full_run.set(false);
            self.spend_limit.set(DEFAULT_SPEND_LIMIT_TEXT.to_string());
            self.deep.set(false);
        }
        self.shown.set(Shown::Scan(key));
        let left = self.job.peek().clone();
        if let Some(job) = left.filter(|_| self.polling.peek().is_none()) {
            self.failure.set(None);
            self.failure_file.set(None);
            self.follow(job);
        }
    }

    /// The scan was discarded or finished: its results go with it. A run still going is kept for
    /// the next results screen.
    fn forget_scan(mut self) {
        if !*self.running.peek() {
            self.clear();
        }
        self.shown.set(if self.job.peek().is_some() {
            Shown::NextScan
        } else {
            Shown::Nothing
        });
    }

    /// Nothing of an earlier run is left. The job in flight and the choices are not touched.
    fn clear(mut self) {
        self.report.set(None);
        let rev = *self.report_rev.peek();
        self.saved_rev.set(rev);
        self.progress.set(None);
        self.det_progress.set(None);
        self.idle_ms.set(None);
        self.checkpoint.set(None);
        self.approve_step.set(ApproveStep::default());
        self.failure.set(None);
        self.failure_file.set(None);
        self.not_asked_for.set(false);
    }

    // ── The report and the saved draft ────────────────────────────────────────────────────

    /// A run set the report, or cleared it: the saved draft does not hold that yet.
    pub(super) fn set_report(mut self, report: Option<ScanReportView>) {
        self.report.set(report);
        self.report_rev += 1;
    }

    /// The report the saved draft holds, unless a run changed it since the draft was written.
    pub fn restore_report(mut self, saved: Option<ScanReportView>) {
        if saved.is_some() && *self.report_rev.peek() == *self.saved_rev.peek() {
            self.report.set(saved);
        }
    }

    pub fn report_rev(self) -> u32 {
        *self.report_rev.peek()
    }

    /// The draft that holds the report of `rev` was saved.
    pub fn report_saved(mut self, rev: u32) {
        let newest = rev.max(*self.saved_rev.peek());
        self.saved_rev.set(newest);
    }

    // ── Starting and following a run ──────────────────────────────────────────────────────

    /// A new start (or its pre-flight) begins: the last failure and its bands go.
    pub fn forget_failure(mut self) {
        forget_job_failure(self.failure, self.failure_file, self.rule_file_focus);
        self.not_asked_for.set(false);
    }

    /// The run block cannot be sent as it is typed: say why. No run failed.
    pub fn refuse(mut self, why: String) {
        self.failure.set(Some(why));
        self.failure_file.set(None);
        self.not_asked_for.set(true);
    }

    /// What the run status chip says (#1514). Reads the signals, so the chip follows them.
    pub fn status(self) -> Option<RunStatus> {
        let failure = self.failure.read();
        let lost_contact = failure.as_deref() == Some(LOST_CONTACT_MESSAGE);
        run_status(RunFacts {
            running: (self.running)(),
            parts: (self.progress)().map(|(done, total, _, _)| (done, total)),
            paused: self.checkpoint.read().as_ref().is_some_and(|c| c.stopped)
                && (self.approve_step)() != ApproveStep::Left,
            lost_contact,
            failed: failure.is_some() && !(self.not_asked_for)(),
        })
    }

    /// Start pressed in the pre-flight panel: one saved server-side job, then its poll.
    pub fn start(mut self, p: PendingStart) {
        self.set_report(None);
        self.progress.set(None);
        self.det_progress.set(None);
        self.checkpoint.set(None);
        self.approve_step.set(ApproveStep::default());
        // A fresh run starting is not a failure: an old message would look like one of this run's.
        self.forget_failure();
        self.running.set(true);
        self.spawn(async move {
            let _guard = crate::loading::LoadingGuard::from_count(self.loading);
            let started = audit_job_start(
                &p.repos,
                &p.rules,
                &p.exec_mode,
                p.incremental,
                p.deep,
                p.run_ai_review,
                p.run_deterministic,
                p.max_cost_usd,
            )
            .await;
            let Some(job) = started else {
                self.running.set(false);
                self.failure.set(Some(
                    "Could not start the background scan (the request to submit it failed). \
                     Please retry."
                        .to_string(),
                ));
                return;
            };
            self.job.set(Some(job.clone()));
            poll_job(job, self).await;
        });
    }

    /// "Run what remains" confirmed, at `limit` when the operator changed it.
    pub fn resume(mut self, run_id: String, limit: Option<f64>) {
        self.forget_failure();
        self.checkpoint.set(None);
        self.approve_step.set(ApproveStep::default());
        self.running.set(true);
        self.spawn(async move {
            let start = || async move { resume_start_at(&run_id, limit).await };
            if let Err(why) = self.run_and_follow(start).await {
                self.running.set(false);
                self.failure.set(Some(why));
            }
        });
    }

    /// The confirming click on a pause at the spend limit: the only one that resumes the run.
    pub fn approve(mut self) {
        let (Some(cp), Some(run_id)) = (
            self.checkpoint.peek().clone(),
            self.report.peek().as_ref().and_then(|a| a.run_id.clone()),
        ) else {
            return;
        };
        let step = *self.approve_step.peek();
        self.forget_failure();
        self.running.set(true);
        self.checkpoint.set(None);
        self.approve_step.set(ApproveStep::Pause);
        self.spawn(async move {
            let paused = cp.clone();
            let start = || async move {
                resume_on_approval(step, &cp, &run_id, |id, usd| async move {
                    resume_start_at(&id, Some(usd)).await
                })
                .await
                .unwrap_or_else(|| Err("the approval was not confirmed".to_string()))
            };
            if let Err(why) = self.run_and_follow(start).await {
                // The run is still paused: keep the pause on screen beside the reason.
                self.checkpoint.set(Some(paused));
                self.running.set(false);
                self.failure.set(Some(why));
            }
        });
    }

    async fn run_and_follow<S, F>(mut self, start: S) -> Result<(), String>
    where
        S: FnOnce() -> F,
        F: std::future::Future<Output = Result<String, String>>,
    {
        run_what_remains(self.loading, start, |job| async move {
            self.job.set(Some(job.clone()));
            poll_job(job, self).await;
        })
        .await
    }

    /// A job this session did not start (Saved inspections resumed one): follow it at once, so it
    /// reports before a results screen for it exists.
    fn follow_a_job_started_elsewhere(mut self) {
        let Some(job) = self.job.read().clone() else {
            return;
        };
        if self.polling.peek().as_ref() == Some(&job) {
            return;
        }
        if *self.shown.peek() == Shown::Nothing {
            self.clear();
            self.shown.set(Shown::NextScan);
        }
        self.follow(job);
    }

    fn follow(mut self, job: String) {
        self.not_asked_for.set(false);
        self.running.set(true);
        self.polling.set(Some(job.clone()));
        self.spawn(async move { poll_job(job, self).await });
    }

    /// The poll of the job is over. `keep_job` when nothing says the job itself ended.
    pub(super) fn poll_ended(mut self, keep_job: bool) {
        self.running.set(false);
        self.progress.set(None);
        self.det_progress.set(None);
        self.polling.set(None);
        if !keep_job {
            self.job.set(None);
        }
    }
}
