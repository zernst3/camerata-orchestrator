//! What the window knows of each project's inspection, kept above the page.
//!
//! The Inspection screen is taken down whenever another screen opens. An inspection goes on
//! meanwhile and costs money, so its progress, a pause at its spend limit, why it failed and its
//! report are held here, one [`RunSession`] for each project, and the loop that asks the server
//! runs here too. A screen that comes back shows what happened while it was away.

use super::*;
use camerata_api_types::cost_checkpoint::CostCheckpoint;
use camerata_ui_core::app_nav::ProjectId;
use camerata_ui_core::inspection_strip::Session;
use dioxus::core::{current_scope_id, Runtime, ScopeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Something the window keeps for each project. Its signals belong to `scope`, which is above the
/// screens that show it.
pub(crate) trait KeptAbove: Clone + 'static {
    fn new_in(scope: ScopeId) -> Self;
}

/// One `T` for each project of the window, made when it is first asked for.
pub(crate) struct Sessions<T: KeptAbove> {
    scope: ScopeId,
    kept: Rc<RefCell<HashMap<ProjectId, T>>>,
}

impl<T: KeptAbove> Clone for Sessions<T> {
    fn clone(&self) -> Self {
        Self {
            scope: self.scope,
            kept: self.kept.clone(),
        }
    }
}

impl<T: KeptAbove> Default for Sessions<T> {
    /// Kept for as long as the component that makes it.
    fn default() -> Self {
        Self {
            scope: current_scope_id(),
            kept: Rc::default(),
        }
    }
}

impl<T: KeptAbove> Sessions<T> {
    pub(crate) fn of(&self, project: &ProjectId) -> T {
        let mut kept = self.kept.borrow_mut();
        kept.entry(project.clone())
            .or_insert_with(|| T::new_in(self.scope))
            .clone()
    }

    /// The projects something is kept of.
    pub(crate) fn projects(&self) -> Vec<ProjectId> {
        self.kept.borrow().keys().cloned().collect()
    }

    /// What is kept of `project`, when anything is.
    pub(crate) fn known(&self, project: &ProjectId) -> Option<T> {
        self.kept.borrow().get(project).cloned()
    }
}

/// The `T` of `project` for a screen: the window's, or one of the screen's own when it is mounted
/// alone or its project is not known.
pub(crate) fn use_kept<T: KeptAbove>(project: Option<&str>) -> T {
    use_hook(|| {
        let of = project.filter(|id| !id.is_empty()).map(ProjectId::new);
        match (try_consume_context::<Sessions<T>>(), of) {
            (Some(all), Some(project)) => all.of(&project),
            _ => T::new_in(current_scope_id()),
        }
    })
}

/// The runs of every project of this window.
pub(crate) type RunSessions = Sessions<RunSession>;

/// Where the inspection of one project stands.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct RunSession {
    /// Where the loop that follows a run lives: above the screen that started it.
    scope: ScopeId,
    /// The report the results show; `None` until an inspection has one.
    pub(in crate::cockpit) audit: Signal<Option<ScanReportView>>,
    /// Whether a run goes on, from the press on.
    pub(in crate::cockpit) auditing: Signal<bool>,
    /// The parts done and planned, the findings so far and the parts that did not run.
    pub(in crate::cockpit) progress: Signal<Option<(usize, usize, usize, usize)>>,
    pub(in crate::cockpit) deterministic: Signal<Option<DetProgressView>>,
    /// Where the run stands against its spend limit. It stays after the run ends, so a pause the
    /// run stopped on is still offered.
    pub(in crate::cockpit) checkpoint: Signal<Option<CostCheckpoint>>,
    /// Where the person stands on approving that pause.
    pub(in crate::cockpit) approval: Signal<ApproveStep>,
    pub(in crate::cockpit) idle_ms: Signal<Option<u128>>,
    /// A wait the provider asked for, as the latest poll served it (#948).
    pub(in crate::cockpit) provider_wait: Signal<Option<ProviderWaitView>>,
    /// Why the last start or run failed.
    pub(in crate::cockpit) failed: Signal<Option<String>>,
    /// The rule file a refused start names (#816), for the failure banner's Show.
    pub(in crate::cockpit) failed_rule_file: Signal<Option<RuleFileProblemView>>,
    /// The job that is followed, for its **Stop inspection**.
    pub(in crate::cockpit) following: Signal<Option<AuditJob>>,
    /// The proposal whose results these are; `None` before the first and after a new start.
    over: Signal<Option<String>>,
}

impl KeptAbove for RunSession {
    fn new_in(scope: ScopeId) -> Self {
        Self {
            scope,
            audit: Signal::new_in_scope(None, scope),
            auditing: Signal::new_in_scope(false, scope),
            progress: Signal::new_in_scope(None, scope),
            deterministic: Signal::new_in_scope(None, scope),
            checkpoint: Signal::new_in_scope(None, scope),
            approval: Signal::new_in_scope(ApproveStep::default(), scope),
            idle_ms: Signal::new_in_scope(None, scope),
            provider_wait: Signal::new_in_scope(None, scope),
            failed: Signal::new_in_scope(None, scope),
            failed_rule_file: Signal::new_in_scope(None, scope),
            following: Signal::new_in_scope(None, scope),
            over: Signal::new_in_scope(None, scope),
        }
    }
}

impl RunSession {
    /// The results screen shows the results over `proposal` from here on. What is kept from another
    /// proposal is not theirs: it goes, and the saved draft says what they hold. A run that goes on
    /// stays, since its report comes to the screen that is there.
    pub(in crate::cockpit) fn take_up(&self, proposal: &str) {
        let mut this = *self;
        if this.over.peek().as_deref() == Some(proposal) {
            return;
        }
        this.over.set(Some(proposal.to_string()));
        this.audit.set(None);
        if !*this.auditing.peek() {
            this.checkpoint.set(None);
            this.approval.set(ApproveStep::default());
            this.failed.set(None);
            this.failed_rule_file.set(None);
        }
    }

    /// The project's inspection was set up anew: the next results start with nothing of these.
    pub(crate) fn start_anew(&self) {
        let mut this = *self;
        this.over.set(None);
    }

    /// What there is to say about the run. `starting`: another one waits for its answer. Reads the
    /// signals, so who draws it is drawn again with every change.
    pub(in crate::cockpit) fn session(&self, starting: bool) -> Session {
        let parts = *self.progress.read();
        let running = *self.auditing.read();
        let failed = self.failed.read().clone();
        Session {
            // The press marks it as running before the server has answered.
            starting,
            running,
            parts: parts.map(|(done, total, ..)| (done, total)),
            out_of_reach: failed.as_deref() == Some(LOST_CONTACT_MESSAGE),
            checkpoint: self.checkpoint.read().clone(),
            left_at_limit: *self.approval.read() == ApproveStep::Left,
            failed,
        }
    }

    /// Clear what the last run left, for one that starts now.
    pub(in crate::cockpit) fn begin(&self) {
        let mut this = *self;
        this.progress.set(None);
        this.deterministic.set(None);
        this.checkpoint.set(None);
        this.approval.set(ApproveStep::default());
        this.auditing.set(true);
    }

    /// The run that was to start did not: `why` is shown.
    pub(in crate::cockpit) fn not_started(&self, why: String) {
        let mut this = *self;
        this.auditing.set(false);
        this.failed.set(Some(why));
    }

    /// Run `work` to its end whichever screen shows by then.
    pub(in crate::cockpit) fn spawn(&self, work: impl std::future::Future<Output = ()> + 'static) {
        Runtime::current().in_scope(self.scope, || {
            dioxus::prelude::spawn(work);
        });
    }

    /// Follow `job` to its end and take its report.
    pub(in crate::cockpit) async fn follow(self, job: AuditJob, jobs: AuditJobs) {
        // Why another one was not started stays only for as long as this one is there.
        let (mut said, mut following) = (self.failed, self.following);
        let before = said.peek().clone();
        following.set(Some(job.clone()));
        poll_job(job, jobs, self).await;
        following.set(None);
        if before.is_some() && *said.peek() == before {
            said.set(None);
        }
    }
}

/// Everything the window keeps above the page of each project's inspection.
#[derive(Clone, Default)]
pub(crate) struct KeptAbovePage {
    runs: Option<RunSessions>,
    reviews: Option<ReviewSessions>,
    tables: Option<crate::cockpit::one_table::KeptTables>,
    picked: Option<super::PickedRepos>,
}

/// What the window keeps, for a control that sets an inspection up anew.
pub(crate) fn use_kept_above() -> KeptAbovePage {
    use_hook(|| KeptAbovePage {
        runs: try_consume_context(),
        reviews: try_consume_context(),
        tables: try_consume_context(),
        picked: try_consume_context(),
    })
}

impl KeptAbovePage {
    /// [`Self::start_anew`] from the Projects home, before any repository is picked for the new
    /// inspection.
    pub(crate) fn set_up_anew(&self, project: &str) {
        self.start_anew(project);
        if let Some(mut picked) = self.picked {
            picked.0.write().forget(project);
        }
    }

    /// The saved draft of `project` was thrown away, or the project itself: the next results start
    /// with nothing of the ones before. A run that goes on is still followed.
    pub(crate) fn start_anew(&self, project: &str) {
        if let Some(tables) = &self.tables {
            tables.start_anew(project);
        }
        let project = ProjectId::new(project);
        if let Some(run) = self.runs.as_ref().and_then(|all| all.known(&project)) {
            run.start_anew();
        }
        if let Some(review) = self.reviews.as_ref().and_then(|all| all.known(&project)) {
            review.start_anew();
        }
    }
}

/// The Bombe turns while a run goes on and the screen that shows it is there.
pub(in crate::cockpit) fn use_bombe_while(running: Signal<bool>) {
    let count = use_context::<crate::loading::LoadingCount>();
    let mut held = use_signal(|| Option::<crate::loading::LoadingGuard>::None);
    use_effect(move || {
        let holds = held.peek().is_some();
        if running() && !holds {
            held.set(Some(crate::loading::LoadingGuard::from_count(count)));
        } else if !running() && holds {
            held.set(None);
        }
    });
}
