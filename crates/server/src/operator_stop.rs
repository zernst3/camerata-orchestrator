//! The operator's stop (#583): Ctrl+C, SIGTERM or SIGHUP (#851) on the command line, and the app's
//! own stop (#567), end a run the same way.
//!
//! [`RunControl`] is the run's control handle. It rides on the run's model seam
//! ([`crate::network_wait::run_model_seam`]), so it sees every send and every batch the run makes:
//!
//! * it holds the run's network wait ([`camerata_llm::network_wait::NetworkWait`]);
//! * it keeps the list of batches the provider accepted and has not finished (a submit adds, a
//!   poll that reads "ended", a fetch or a cancel removes);
//! * once stopped, it refuses every new send and every new batch at once, with class
//!   `OutageStop` ("never tried"), so no part starts after the stop.
//!
//! [`RunControl::stop`] is THE stop: it refuses further dispatch, ends every network wait, and
//! asks the provider to cancel every live batch, so nothing keeps running and billing after the
//! operator said stop. A batch the provider would not cancel comes back in the [`StopReport`],
//! with its id, so it lands in the failure report. What the run already finished is in its run
//! folder (the journal writes every reply as it comes), and `--resume` runs what remains; a
//! canceled batch's finished items are fetched by that resume, never paid for twice.
//!
//! The app's stop calls the same [`RunControl::stop`] on the control it handed to its seam.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use camerata_llm::network_wait::NetworkWait;
use futures::FutureExt;
use serde::{Deserialize, Serialize};

use crate::ai_audit::BatchApi;
use crate::failure::{FailureClass, LlmCallFailure};

/// The longest the stop waits on the provider to cancel one batch (the cancels run at once, side
/// by side). A cancel that does not answer in time is recorded as not canceled, so the operator
/// knows to cancel it by hand. Seven seconds leaves the rest of the command line's 10 second exit
/// window (owner's binding answer, 2026-11-30) to write the failure report and the run record.
pub const CANCEL_TIMEOUT: Duration = Duration::from_secs(7);

/// How long [`run_until_stopped`] keeps polling a stopped run while a batch submit is still on
/// its way: long enough for the provider to answer it and for the batch it accepted to be
/// canceled, short enough to fit the command line's 10 second exit window beside the stop's own
/// cancels (they run side by side).
pub const STOP_DRAIN: Duration = CANCEL_TIMEOUT;

/// What a refused send says, once the run was stopped.
pub const STOPPED_TEXT: &str = "the operator stopped this inspection before this part was sent";

/// What a part refused after the run's outage stop says.
pub const OUTAGE_TEXT: &str =
    "the run stopped because the model provider could not be reached, so this part was not sent";

/// Why a batch is not canceled when its cancel panicked inside Camerata (#851). The panic's own
/// text is not copied: it is the code's, not the provider's.
pub const CANCEL_PANICKED: &str = "the cancel failed inside Camerata before the provider \
     answered, so the batch may still run and be billed; cancel it in the provider console";

/// A batch the stop asked the provider to cancel and could not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UncanceledBatch {
    pub batch_id: String,
    /// Why, in the provider's words where it gave any (scrubbed). Operator only.
    pub error: String,
}

/// The command line's stop listener ended the process itself before the stop finished (#697): a
/// second signal, or the stop still at work near the end of its exit window. The listener then
/// canceled the batches it could reach ([`RunControl::cancel_reachable`]) and wrote this note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForcedExit {
    /// The signal that stopped the run ("Ctrl+C", "SIGTERM" or "SIGHUP").
    pub signal: String,
    /// Why the exit was forced, in plain words.
    pub reason: String,
}

/// What [`RunControl::stop`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopReport {
    /// RFC3339 UTC time of the stop.
    pub at: String,
    /// Every live batch the provider canceled.
    pub canceled: Vec<String>,
    /// Every live batch it did not, with the reason. Each may still run and be billed.
    pub not_canceled: Vec<UncanceledBatch>,
    /// Set when the command line's listener forced the exit and wrote this report itself (#697).
    /// `serde(default)` so a report written before it existed still loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forced_exit: Option<ForcedExit>,
}

/// The run's control handle. See the module docs.
#[derive(Default)]
pub struct RunControl {
    wait: NetworkWait,
    stopped: AtomicBool,
    /// Set once the run's outage stop tripped ([`Self::note_outage_stop`]).
    outage: AtomicBool,
    /// Why the run's health record stopped it, as a clause after "the run stopped because"
    /// ([`Self::note_outage_stop_because`]); the provider not being reached when unset.
    stop_phrase: Mutex<Option<&'static str>>,
    /// Live batches, by id, with the API that accepted each (to cancel it through).
    live: Mutex<Vec<(String, Arc<dyn BatchApi>)>>,
    /// Batches whose cancel was asked and has not answered yet. A forced exit asks again for each
    /// ([`Self::cancel_reachable`]): the thread waiting on the first answer may never run again.
    canceling: Mutex<Vec<(String, Arc<dyn BatchApi>)>>,
    /// Every cancel that answered, in order, with its outcome (`Err`: why not), the stop's and
    /// the late submits' alike. A forced exit's report starts from these, so a batch the stop
    /// already heard back on is listed even though the stop's own report never got written.
    answered: Mutex<Vec<(String, Result<(), String>)>>,
    /// The run's operator ledger file, once the run knows it: the stop's failure report goes
    /// beside it.
    ledger_file: Mutex<Option<PathBuf>>,
    /// The run's folder, once it exists: the stop notes itself there, and names the run that
    /// `--resume` takes.
    store: Mutex<Option<Arc<crate::run_store::RunStore>>>,
    /// The id of the run last attached, kept after its folder is let go: a stop that lands after
    /// a piece of work released the folder (the recheck's re-ask) still names the run.
    last_run_id: Mutex<Option<String>>,
    /// Batch submits on their way to the provider ([`Self::submit_started`]).
    submits_in_flight: std::sync::atomic::AtomicUsize,
    /// Batches the provider accepted after the stop began: canceled by the submit itself
    /// (`Ok`), or not (`Err`, why). [`run_until_stopped`] adds them to the stop's report.
    late: Mutex<Vec<(String, Result<(), String>)>>,
}

/// Counts one batch submit in flight while it lives ([`RunControl::submit_started`]).
pub struct SubmitInFlight<'a>(&'a RunControl);

impl Drop for SubmitInFlight<'_> {
    fn drop(&mut self) {
        self.0.submits_in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

impl std::fmt::Debug for RunControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunControl")
            .field("stopped", &self.is_stopped())
            .field("live", &self.live_batches())
            .finish_non_exhaustive()
    }
}

impl RunControl {
    pub fn new() -> Self {
        Self::default()
    }

    /// The run's network wait.
    pub fn network_wait(&self) -> &NetworkWait {
        &self.wait
    }

    /// True once [`Self::stop`] began.
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// The run's outage stop tripped (the run's health record, #582): every network wait ends at
    /// its next step and no further request is sent. Unlike [`Self::stop`], nothing is canceled:
    /// a batch the provider is running still finishes, and a resume reads it.
    pub fn note_outage_stop(&self) {
        self.outage.store(true, Ordering::SeqCst);
        self.wait.stop();
    }

    /// [`Self::note_outage_stop`], naming why (the health record's own clause: a rate limit that
    /// would not clear, a billing refusal, the provider not reached), so a part refused after it
    /// says the right thing.
    pub fn note_outage_stop_because(&self, phrase: &'static str) {
        *self
            .stop_phrase
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(phrase);
        self.note_outage_stop();
    }

    /// True once the run sends nothing more: the operator stopped it, or its outage stop tripped.
    pub fn refuses_sends(&self) -> bool {
        self.is_stopped() || self.outage.load(Ordering::SeqCst)
    }

    /// The error a send gets once the run sends nothing more: class `OutageStop`, never tried.
    pub fn refusal(&self) -> anyhow::Error {
        let phrase = *self
            .stop_phrase
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let text = match (self.is_stopped(), phrase) {
            (true, _) => STOPPED_TEXT.to_string(),
            (false, Some(phrase)) => {
                format!("the run stopped because {phrase}, so this part was not sent")
            }
            (false, None) => OUTAGE_TEXT.to_string(),
        };
        anyhow::Error::new(LlmCallFailure::new(FailureClass::OutageStop, text))
    }

    /// The ids of the batches the provider accepted and has not finished, sorted.
    pub fn live_batches(&self) -> Vec<String> {
        let ids: BTreeSet<String> = self.live_lock().iter().map(|(id, _)| id.clone()).collect();
        ids.into_iter().collect()
    }

    fn live_lock(&self) -> std::sync::MutexGuard<'_, Vec<(String, Arc<dyn BatchApi>)>> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn canceling_lock(&self) -> std::sync::MutexGuard<'_, Vec<(String, Arc<dyn BatchApi>)>> {
        self.canceling
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn answered_lock(&self) -> std::sync::MutexGuard<'_, Vec<(String, Result<(), String>)>> {
        self.answered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Move every live batch to the canceling list in one step (both locks held, live first), so
    /// a forced exit looking in between never finds a batch on neither list. Returns what moved.
    fn take_live_into_canceling(&self) -> Vec<(String, Arc<dyn BatchApi>)> {
        let mut live = self.live_lock();
        let mut canceling = self.canceling_lock();
        let moved: Vec<(String, Arc<dyn BatchApi>)> = std::mem::take(&mut *live);
        for (id, api) in &moved {
            if !canceling.iter().any(|(c, _)| c == id) {
                canceling.push((id.clone(), api.clone()));
            }
        }
        moved
    }

    /// A batch submit leaves for the provider; it counts as in flight until the guard drops (the
    /// submit answered, and a batch accepted after a stop was canceled or not).
    pub fn submit_started(&self) -> SubmitInFlight<'_> {
        self.submits_in_flight.fetch_add(1, Ordering::SeqCst);
        SubmitInFlight(self)
    }

    /// Batch submits on their way to the provider right now.
    pub fn submits_in_flight(&self) -> usize {
        self.submits_in_flight.load(Ordering::SeqCst)
    }

    /// The provider accepted `batch_id` after the stop began, and the submit asked it to cancel
    /// the batch: `Ok` when it did, `Err` (why) when not. The stop's report lists it either way.
    pub fn note_late_cancel(&self, batch_id: &str, outcome: Result<(), String>) {
        if outcome.is_ok() {
            self.note_batch_finished(batch_id);
        }
        self.answered_lock()
            .push((batch_id.to_string(), outcome.clone()));
        self.late
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((batch_id.to_string(), outcome));
    }

    /// Fold what happened after the stop's own cancels into `report`: each batch accepted late,
    /// canceled or not, and each batch still live (accepted, its cancel not done when the run was
    /// dropped). A submit still on its way is named too: the provider may yet accept it.
    fn settle_late(&self, report: &mut StopReport) {
        let late: Vec<(String, Result<(), String>)> = std::mem::take(
            &mut *self
                .late
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        for (id, outcome) in late {
            match outcome {
                Ok(()) => report.canceled.push(id),
                Err(error) => report.not_canceled.push(UncanceledBatch {
                    batch_id: id,
                    error,
                }),
            }
        }
        for id in self.live_batches() {
            if !report.not_canceled.iter().any(|b| b.batch_id == id) {
                report.not_canceled.push(UncanceledBatch {
                    batch_id: id,
                    error: "accepted as the run stopped; its cancel had not finished when the run \
                            exited"
                        .to_string(),
                });
            }
        }
        let pending = self.submits_in_flight();
        if pending > 0 {
            report.not_canceled.push(UncanceledBatch {
                batch_id: "(not known yet)".to_string(),
                error: format!(
                    "{pending} batch submit(s) were still on their way when the run exited; the \
                     provider may still accept them, so check the console"
                ),
            });
        }
        report.canceled.sort();
        report.canceled.dedup();
        report
            .not_canceled
            .sort_by(|a, b| a.batch_id.cmp(&b.batch_id));
    }

    /// The provider accepted `batch_id` through `api`.
    pub fn note_batch_submitted(&self, batch_id: &str, api: Arc<dyn BatchApi>) {
        let mut live = self.live_lock();
        if !live.iter().any(|(id, _)| id == batch_id) {
            live.push((batch_id.to_string(), api));
        }
    }

    /// `batch_id` is no longer running at the provider (it ended, was fetched or canceled).
    pub fn note_batch_finished(&self, batch_id: &str) {
        self.live_lock().retain(|(id, _)| id != batch_id);
    }

    /// The run polled `batch_id` and the provider has never told this process about it: a resume
    /// polling a batch an earlier process submitted. It is live until it ends.
    pub fn note_batch_polled(&self, batch_id: &str, api: Arc<dyn BatchApi>, ended: bool) {
        if ended {
            self.note_batch_finished(batch_id);
        } else {
            self.note_batch_submitted(batch_id, api);
        }
    }

    /// Where the run's operator ledger is written; the stop's failure report goes beside it.
    pub fn set_ledger_file(&self, path: PathBuf) {
        *self
            .ledger_file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(path);
    }

    pub fn ledger_file(&self) -> Option<PathBuf> {
        self.ledger_file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The run's folder, once it exists ([`crate::network_wait::run_model_seam`] attaches it).
    pub fn attach_store(&self, store: Arc<crate::run_store::RunStore>) {
        *self
            .last_run_id
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(store.run_id());
        *self.store_lock() = Some(store);
    }

    fn store_lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<crate::run_store::RunStore>>> {
        self.store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The run's folder, once it is attached.
    pub fn store(&self) -> Option<Arc<crate::run_store::RunStore>> {
        self.store_lock().clone()
    }

    /// The run's saved id, once its folder exists.
    pub fn run_id(&self) -> Option<String> {
        self.store_lock().as_ref().map(|s| s.run_id())
    }

    /// The run this control last held, kept after its folder is let go
    /// ([`Self::release_store`]): what `--resume` takes after a stop.
    pub fn last_run_id(&self) -> Option<String> {
        self.last_run_id
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Let go of the run's folder, so a resume in this same process can open it.
    pub fn release_store(&self) {
        *self.store_lock() = None;
    }

    /// THE stop. From the first instruction no new send or batch leaves the run, and every network
    /// wait ends at its next step. Then every live batch is canceled at the provider, each within
    /// [`CANCEL_TIMEOUT`], and the result says which were and which were not. Calling it again
    /// cancels nothing twice: a batch leaves the live list once its cancel was asked. (The command
    /// line's forced exit, [`Self::cancel_reachable`], asks again for a cancel that never
    /// answered.)
    pub async fn stop(&self) -> StopReport {
        self.stopped.store(true, Ordering::SeqCst);
        self.wait.stop();
        let live = self.take_live_into_canceling();
        let mut report = StopReport {
            at: crate::client_source::records::now_rfc3339(),
            ..StopReport::default()
        };
        for (id, outcome) in self.cancel_each(live, CANCEL_TIMEOUT).await {
            match outcome {
                Ok(()) => report.canceled.push(id),
                Err(error) => report.not_canceled.push(UncanceledBatch {
                    batch_id: id,
                    error,
                }),
            }
        }
        report.canceled.sort();
        report
            .not_canceled
            .sort_by(|a, b| a.batch_id.cmp(&b.batch_id));
        // The run folder says it was stopped, and by whom, beside what the journal saved.
        if let Some(store) = self.store_lock().as_ref() {
            let mut note = format!("stopped by the operator at {}", report.at);
            if !report.not_canceled.is_empty() {
                let ids: Vec<&str> = report
                    .not_canceled
                    .iter()
                    .map(|b| b.batch_id.as_str())
                    .collect();
                note.push_str(&format!(
                    "; these batches could not be canceled and may still be billed: {}",
                    ids.join(", ")
                ));
            }
            // `add_note` saves the run record.
            store.add_note(&note);
        }
        report
    }
}

impl RunControl {
    /// Ask the provider to cancel each of `batches` (already on the canceling list) at once, side
    /// by side, each within `within`. Each outcome is kept on the control as it answers
    /// (`Err`: why not) and the batch leaves the canceling list; all are returned in the end.
    async fn cancel_each(
        &self,
        batches: Vec<(String, Arc<dyn BatchApi>)>,
        within: Duration,
    ) -> Vec<(String, Result<(), String>)> {
        let cancels = batches.into_iter().map(|(id, api)| async move {
            // A cancel that panics (a broken provider implementation) is this batch's failure,
            // never the stop's (#851): the batch is listed by id, and the other cancels and the
            // report go on.
            let cancel = std::panic::AssertUnwindSafe(api.cancel_batch(&id)).catch_unwind();
            let outcome = match tokio::time::timeout(within, cancel).await {
                Ok(Ok(Ok(()))) => Ok(()),
                Ok(Ok(Err(e))) => Err(crate::failure::scrub_message(
                    &crate::ai_audit::disclosable_error(&format!("{e:#}")),
                    crate::failure::MAX_RECORD_MESSAGE_CHARS,
                )),
                Ok(Err(_panic)) => Err(CANCEL_PANICKED.to_string()),
                Err(_elapsed) => Err(unanswered_within(within)),
            };
            self.answered_lock().push((id.clone(), outcome.clone()));
            self.canceling_lock().retain(|(c, _)| c != &id);
            (id, outcome)
        });
        futures::future::join_all(cancels).await
    }

    /// The command line's forced exit (#697): the process ends soon, whether or not
    /// [`Self::stop`] ever ran or heard back (a pipeline thread that never yields again keeps it
    /// from running, or from hearing back on its cancels). From the first instruction no new send
    /// or batch leaves the run. Then every batch this control still holds is canceled, each within
    /// `within`: every live batch, and every batch whose cancel was asked and has not answered
    /// (asked again: the first answer may never be heard). `cut_short` ends the wait early (the
    /// operator pressed Ctrl+C once more).
    ///
    /// The report is the whole stop, not just this round: every cancel that ever answered on this
    /// control (the stop's own and the late submits' included; a batch any cancel canceled counts
    /// as canceled), every batch whose cancel did not answer before the exit, every batch still
    /// live and any submit still on its way, each listed by id. It does not touch the run folder:
    /// the blocked pipeline may hold it.
    pub async fn cancel_reachable(
        &self,
        within: Duration,
        cut_short: impl std::future::Future<Output = ()>,
    ) -> StopReport {
        self.stopped.store(true, Ordering::SeqCst);
        self.wait.stop();
        self.take_live_into_canceling();
        let targets: Vec<(String, Arc<dyn BatchApi>)> = self.canceling_lock().clone();
        let target_ids: Vec<String> = targets.iter().map(|(id, _)| id.clone()).collect();
        tokio::select! {
            _ = self.cancel_each(targets, within) => {}
            () = cut_short => {}
        }
        let mut report = StopReport {
            at: crate::client_source::records::now_rfc3339(),
            ..StopReport::default()
        };
        let answered = self.answered_lock().clone();
        let mut ids: Vec<&String> = answered.iter().map(|(id, _)| id).collect();
        ids.sort();
        ids.dedup();
        for id in ids {
            let mut outcomes = answered.iter().filter(|(a, _)| a == id).map(|(_, o)| o);
            if outcomes.clone().any(Result::is_ok) {
                report.canceled.push(id.clone());
            } else if let Some(Err(error)) = outcomes.next_back() {
                report.not_canceled.push(UncanceledBatch {
                    batch_id: id.clone(),
                    error: error.clone(),
                });
            }
        }
        let listed = |report: &StopReport, id: &str| {
            report.canceled.iter().any(|c| c == id)
                || report.not_canceled.iter().any(|b| b.batch_id == id)
        };
        for id in target_ids {
            if !listed(&report, &id) {
                report.not_canceled.push(UncanceledBatch {
                    batch_id: id,
                    error: "the process exited before the provider answered the cancel".to_string(),
                });
            }
        }
        for id in self.live_batches() {
            if !listed(&report, &id) {
                report.not_canceled.push(UncanceledBatch {
                    batch_id: id,
                    error: "accepted as the run stopped; not canceled before the process exited"
                        .to_string(),
                });
            }
        }
        let pending = self.submits_in_flight();
        if pending > 0 {
            report.not_canceled.push(UncanceledBatch {
                batch_id: "(not known yet)".to_string(),
                error: format!(
                    "{pending} batch submit(s) were still on their way when the process exited; \
                     the provider may still accept them, so check the console"
                ),
            });
        }
        report.canceled.sort();
        report
            .not_canceled
            .sort_by(|a, b| a.batch_id.cmp(&b.batch_id));
        report
    }
}

/// Why a cancel given `within` is listed as not canceled when it did not answer. A forced exit
/// that came in the window's last instant has no time left to give (#697): saying "within 0
/// seconds" would read as a fault of the provider.
fn unanswered_within(within: Duration) -> String {
    if within.as_secs_f64() < 0.05 {
        "no time was left before the exit to wait for the cancel".to_string()
    } else {
        format!(
            "the provider did not answer the cancel within {}",
            seconds(within)
        )
    }
}

/// `d` for the operator: "7 seconds", "1.5 seconds".
fn seconds(d: Duration) -> String {
    if d.subsec_millis() == 0 {
        format!("{} seconds", d.as_secs())
    } else {
        format!("{:.1} seconds", d.as_secs_f64())
    }
}

/// How a run under [`run_until_stopped`] ended.
#[derive(Debug)]
pub enum Ended<T> {
    /// The run finished on its own, with this result.
    Finished(T),
    /// The operator stopped it first; the run's future was dropped after [`RunControl::stop`].
    Stopped(StopReport),
}

/// Drive `run` until it finishes or `stop` resolves (the operator's signal), whichever comes
/// first. On a stop, [`RunControl::stop`] refuses every new send and cancels every live batch,
/// and the run is KEPT POLLED alongside it: a batch submit that was on its way
/// when the signal came gets its answer, and the batch the provider accepted is canceled by the
/// submit itself. While such a submit is still on its way the run is polled a little longer, at
/// most [`STOP_DRAIN`] from the signal. Then the run is dropped where it stood; everything it
/// finished is already in the run folder. The report names every batch accepted late, canceled
/// or not, and any submit still on its way.
pub async fn run_until_stopped<T>(
    control: &RunControl,
    run: impl std::future::Future<Output = T>,
    stop: impl std::future::Future<Output = ()>,
) -> Ended<T> {
    tokio::pin!(run);
    tokio::pin!(stop);
    tokio::select! {
        biased;
        out = &mut run => return Ended::Finished(out),
        () = &mut stop => {}
    }
    let deadline = tokio::time::Instant::now() + STOP_DRAIN;
    let mut run_done = false;
    let stopping = control.stop();
    tokio::pin!(stopping);
    let mut report = loop {
        tokio::select! {
            report = &mut stopping => break report,
            _ = &mut run, if !run_done => run_done = true,
        }
    };
    while !run_done && control.submits_in_flight() > 0 {
        tokio::select! {
            _ = &mut run => run_done = true,
            () = tokio::time::sleep_until(deadline) => break,
            () = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
    }
    control.settle_late(&mut report);
    Ended::Stopped(report)
}

tokio::task_local! {
    /// The run control of the run this task belongs to ([`with_run_control`]).
    static RUN_CONTROL: Arc<RunControl>;
}

/// Run `fut` as part of the run `control` controls: a meter made inside it links the run's
/// outage stop to `control` ([`crate::ai_audit::UsageMeter::with_controls`]), so a call waiting
/// out the network never sends after the run stopped. Scoped to this task, like the run's
/// checkpoint folder and prompt seed.
pub async fn with_run_control<F: std::future::Future>(
    control: Arc<RunControl>,
    fut: F,
) -> F::Output {
    RUN_CONTROL.scope(control, fut).await
}

/// The control of the run this task belongs to, inside [`with_run_control`].
pub fn current_run_control() -> Option<Arc<RunControl>> {
    RUN_CONTROL.try_with(Arc::clone).ok()
}

/// Lets go of the run's folder on `control` when dropped ([`RunControl::release_store`]): a piece
/// of work that attached the folder for its calls (the recheck's re-ask) holds it no longer than
/// it runs, whichever way it ends.
pub struct ReleaseStoreOnDrop(pub Arc<RunControl>);

impl Drop for ReleaseStoreOnDrop {
    fn drop(&mut self) {
        self.0.release_store();
    }
}

/// How often [`stop_on_cancel`] looks at the app's cancel flag.
pub const CANCEL_POLL: Duration = Duration::from_millis(200);

/// A task that stops a run's control when the app's cancel flag is set; it ends with the guard.
/// Hold it for as long as the run lasts, then [`CancelWatch::finish`] it.
pub struct CancelWatch {
    task: Option<tokio::task::JoinHandle<()>>,
    control: Arc<RunControl>,
}

impl CancelWatch {
    /// The run is over. A stop that has begun is let finish: each of its cancels is bounded by
    /// [`CANCEL_TIMEOUT`], and until it ends it holds the batch APIs it cancels through, and so the
    /// run's folder and lock. It writes its note on the run's record (the batches it could not
    /// cancel) at its end, so the control keeps the folder until then. Otherwise the watch is
    /// ended. Either way the watch's task is gone and the control has let go of the folder when
    /// this returns, so a job that reads its end after it (#947) never reads it while the stop
    /// still holds the run.
    pub async fn finish(mut self) {
        if let Some(task) = self.task.take() {
            if !self.control.is_stopped() {
                task.abort();
            }
            // An aborted task has dropped everything it held once its handle answers.
            let _ = task.await;
        }
        self.control.release_store();
    }
}

impl Drop for CancelWatch {
    /// A watch dropped without [`CancelWatch::finish`] (its run's future was dropped) ends its
    /// task and lets go of the run's folder.
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.control.release_store();
    }
}

/// Watch `canceled` (the app's cancel: a flag on the job, set by the cockpit's Stop) and call
/// [`RunControl::stop`] once it reads true, so the cancel refuses every later send, ends every
/// network wait without another send and cancels the live batches, exactly as the command
/// line's Ctrl+C does. The run itself is left to end on its own (the job's own cancel handling
/// saves what it finished). Must be called inside a Tokio runtime.
pub fn stop_on_cancel(
    control: Arc<RunControl>,
    canceled: impl Fn() -> bool + Send + 'static,
) -> CancelWatch {
    let watched = control.clone();
    CancelWatch {
        task: Some(tokio::spawn(async move {
            loop {
                if watched.is_stopped() {
                    return;
                }
                if canceled() {
                    watched.stop().await;
                    return;
                }
                tokio::time::sleep(CANCEL_POLL).await;
            }
        })),
        control,
    }
}

#[cfg(test)]
#[path = "operator_stop_tests.rs"]
mod tests;
