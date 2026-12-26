//! What the run's meter tells the app's scan job beyond the run's own figures.
//!
//! * **Activity (#195).** The live scan view warns of a stall when the scan job has been idle for
//!   two minutes. The agent finder never passed the job to its pieces, so a finder that answered
//!   turn after turn read as idle from the moment the deterministic tools ended, and the warning
//!   came up over a run that was working. Every call the meter records (a reply, a timed-out
//!   call, a stored reply replayed) and every finder call that starts or ends now counts as
//!   activity on the job ([`UsageMeter::note_activity`]). Nothing else does: a call that is still
//!   waiting on the provider is not progress, so a hung call still reads as a stall.
//! * **One spend figure (#197).** Three readings show what a run spent: the usage meter in the
//!   nav (the app's usage ledger), the cost panel ("Spent ... of ... approved", the job's cost
//!   checkpoint) and the actual cost on the report (the run's meter). They disagreed twice over:
//!   - two kinds of paid call never pass through the shared model client, which is what feeds the
//!     ledger: the agent finder's own calls (both transports post or spawn themselves) and the
//!     rows of a Message Batch (fetched as a results file). The meter now hands exactly those on
//!     to the ledger ([`UsageMeter::forward_to_app_usage`]), once each; a call through the shared
//!     client is left to the client, so nothing is counted twice, and a stored reply a resume
//!     replays was paid by an earlier attempt and is not passed on again;
//!   - the cost panel learned the spend only when a piece ended or a pause was recorded, so every
//!     call after that (the joints call, the stages after the finder) was missing from it. After
//!     every recorded call the job now hears the run's whole spend, the figure the spend limit is
//!     checked against ([`crate::jobs::JobStore::note_spent`]).

use super::UsageMeter;
use crate::stage_telemetry::Stage;

/// The app's scan job a meter follows ([`UsageMeter::follow_job`]).
#[derive(Clone)]
pub(crate) struct JobLink {
    jobs: crate::jobs::JobStore,
    id: String,
}

/// True for the stages whose calls never pass through the shared model client, so the app's
/// usage ledger hears of them only from the meter. The agent finder's two transports make their
/// own calls: the API transport posts its own requests and the command line transport spawns its
/// own program.
pub(crate) fn stage_bypasses_shared_client(stage: Stage) -> bool {
    matches!(stage, Stage::Finder)
}

impl UsageMeter {
    /// Follow the app's scan job `id`: every cost checkpoint reaches the job state the UI polls,
    /// every sign of progress counts as activity on the job (#195), the job's cost panel hears
    /// the run's spend after every call, and the paid calls that skip the shared model client
    /// reach the app's usage ledger when the jobs are the app's (#197). The scan's own meter and
    /// each later stage's meter call this, so none of them misses a part.
    pub fn follow_job(&self, jobs: &crate::jobs::JobStore, id: &str) {
        let (sink_jobs, sink_id) = (jobs.clone(), id.to_string());
        self.set_job_sink(crate::cost_checkpoint::CheckpointSink::new(move |cp| {
            sink_jobs.set_cost_checkpoint(&sink_id, cp.clone());
        }));
        *self.job_link() = Some(JobLink {
            jobs: jobs.clone(),
            id: id.to_string(),
        });
    }

    fn job_link(&self) -> std::sync::MutexGuard<'_, Option<JobLink>> {
        self.job_link
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The run moved: a call came back or ended, or a finder call started. No-op when the meter
    /// follows no job.
    pub fn note_activity(&self) {
        let link = self.job_link().clone();
        if let Some(link) = link {
            link.jobs.touch_activity(&link.id);
        }
    }

    /// A finder call is waiting out a rate limit or an overload the provider answered with
    /// (#948): the job counts it as activity and its liveness label says "paused: rate limited",
    /// as a stage waiting on a batch does ([`crate::jobs::JobStore::note_paused`]). No-op when
    /// the meter follows no job.
    pub fn note_paused(&self) {
        let link = self.job_link().clone();
        if let Some(link) = link {
            link.jobs.note_paused(&link.id);
        }
    }

    /// A finder call starts waiting out a rate limit or an overload until `until` (#948): the job
    /// counts it as activity ([`Self::note_paused`]) and its poll serves the wait, so the live view
    /// says the scan is waiting on the provider and when it retries. The wait shows until the
    /// returned guard is dropped. `None` when the meter follows no job.
    pub fn provider_wait_started(
        &self,
        until: tokio::time::Instant,
        reason: crate::jobs::ProviderWaitReason,
    ) -> Option<crate::jobs::ProviderWaitGuard> {
        let link = self.job_link().clone()?;
        link.jobs.note_paused(&link.id);
        Some(link.jobs.provider_wait_started(&link.id, until, reason))
    }

    /// The watcher a model client tells while a turn streams (#984): each content event moves
    /// the activity clock of the job this meter follows ([`Self::note_activity`]).
    pub fn turn_progress(self: &std::sync::Arc<Self>) -> camerata_llm::TurnProgress {
        let meter = std::sync::Arc::clone(self);
        camerata_llm::TurnProgress::new(move || meter.note_activity())
    }

    /// After a recorded call: the run's folder keeps what the run has spent in all, and the job
    /// hears of it and that the run moved.
    pub(super) fn tell_job_after_call(&self) {
        if let Some(folder) = &self.controls.checkpoint.run_folder {
            crate::cost_checkpoint::RunSpend::keep(folder, self.limit_spend_usd());
        }
        let link = self.job_link().clone();
        if let Some(link) = link {
            link.jobs.touch_activity(&link.id);
            link.jobs.note_spent(&link.id, self.limit_spend_usd());
        }
    }

    /// Hand a paid call that did not pass through the shared model client on to the app's usage
    /// ledger, when the run is an app job ([`Self::follow_job`]).
    pub(super) fn forward_to_app_usage(&self, r: &crate::llm::LlmResponse) {
        let link = self.job_link().clone();
        if let Some(ledger) = link.and_then(|l| l.jobs.usage_ledger()) {
            ledger.record(r.model.as_str(), r);
        }
    }

    /// [`Self::record_stage`] for one row of a Message Batch: rows are fetched as a results file,
    /// never through the shared model client, so the app's usage ledger hears of them here.
    pub fn record_batch_row(&self, stage: Stage, r: &crate::llm::LlmResponse) {
        self.record_stage(stage, r);
        if !stage_bypasses_shared_client(stage) {
            // A finder stage is already passed on by `record_stage`.
            self.forward_to_app_usage(r);
        }
    }
}

#[cfg(test)]
#[path = "app_signals_tests.rs"]
mod tests;
