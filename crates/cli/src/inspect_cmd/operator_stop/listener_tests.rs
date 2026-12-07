#![allow(clippy::unwrap_used)]
//! #697: the listener's forced exit cancels the live batches it can reach before it ends the
//! process, and writes a stop note naming each batch, even while the pipeline's thread is blocked
//! and the run's own stop never ran. The process exit is a seam here (it records the code), and so
//! are the signals (a channel) and the window (short, so the window's own path runs in seconds).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use camerata_server::ai_audit::BatchApi;
use camerata_server::llm::{
    BatchItem, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest, LlmResponse,
};
use camerata_server::operator_stop::RunControl;

use super::super::{run_stoppable, EXIT_INTERRUPTED, EXIT_TERMINATED};
use super::*;
use crate::inspect_cmd::InspectError;

/// How a stand-in batch answers a cancel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cancel {
    Answers,
    Refused,
    NeverAnswers,
    /// The first cancel of the batch never answers, a later one does.
    FirstNeverAnswers,
    /// The cancel panics (a broken provider implementation).
    Panics,
}

/// A stand-in provider that holds live batches and records every cancel asked of it.
struct Provider {
    cancel: Vec<(String, Cancel)>,
    asked: Mutex<Vec<String>>,
    calls: AtomicUsize,
}

impl Provider {
    fn new(cancel: &[(&str, Cancel)]) -> Arc<Self> {
        Arc::new(Self {
            cancel: cancel
                .iter()
                .map(|(id, how)| ((*id).to_string(), *how))
                .collect(),
            asked: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        })
    }

    fn asked(&self) -> Vec<String> {
        let mut asked = self.asked.lock().unwrap().clone();
        asked.sort();
        asked
    }
}

#[async_trait::async_trait]
impl LlmPort for Provider {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("the stand-in provider sends nothing")
    }
    async fn complete_streaming(
        &self,
        _req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("the stand-in provider sends nothing")
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[async_trait::async_trait]
impl BatchApi for Provider {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, _items: Vec<BatchItem>) -> anyhow::Result<String> {
        anyhow::bail!("the stand-in provider takes no new batch")
    }
    async fn poll(&self, _batch_id: &str) -> anyhow::Result<BatchStatus> {
        anyhow::bail!("not polled here")
    }
    async fn fetch(&self, _batch_id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        anyhow::bail!("not fetched here")
    }
    async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let call = {
            let mut asked = self.asked.lock().unwrap();
            let before = asked.iter().filter(|a| *a == batch_id).count();
            asked.push(batch_id.to_string());
            before
        };
        let how = self
            .cancel
            .iter()
            .find(|(id, _)| id == batch_id)
            .map_or(Cancel::Answers, |(_, how)| *how);
        match how {
            Cancel::Answers => Ok(()),
            Cancel::Refused => anyhow::bail!("Message Batches API HTTP 500: internal error"),
            Cancel::NeverAnswers => std::future::pending().await,
            Cancel::FirstNeverAnswers if call == 0 => std::future::pending().await,
            Cancel::FirstNeverAnswers => Ok(()),
            Cancel::Panics => panic!("the stand-in cancel panicked"),
        }
    }
}

/// The test's own signals: each one sent on the channel is a SIGINT or a SIGTERM.
struct TestSignals(tokio::sync::mpsc::UnboundedReceiver<StopSignal>);

impl SignalSource for TestSignals {
    async fn next(&mut self) -> StopSignal {
        match self.0.recv().await {
            Some(signal) => signal,
            None => std::future::pending().await,
        }
    }
}

/// A listener over the test's signals and `window`, whose exit records the code.
fn listener(
    window: ExitWindow,
) -> (
    StopListener,
    tokio::sync::mpsc::UnboundedSender<StopSignal>,
    Receiver<i32>,
) {
    let (signal_tx, signal_rx) = tokio::sync::mpsc::unbounded_channel();
    let (exit_tx, exit_rx) = std::sync::mpsc::channel::<i32>();
    let listener = spawn_listener(
        move || Some(TestSignals(signal_rx)),
        window,
        move |code| {
            let _ = exit_tx.send(code);
        },
    );
    (listener, signal_tx, exit_rx)
}

/// A run under [`run_stoppable`] on a thread of its own: its pipeline gives the provider's
/// batches to the run's control as live, says so, and then blocks its thread until released, as
/// a stuck pipeline would. With `after_stop`, it keeps yielding until the run's own stop began
/// and blocks only then (the stop's cancels are on their way and never get polled again).
struct BlockedRun {
    ledger: std::path::PathBuf,
    ready: Receiver<()>,
    release: Sender<()>,
    thread: std::thread::JoinHandle<Result<(), Ended>>,
    _dir: tempfile::TempDir,
}

/// How the run's pipeline behaves once its batches are live.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pipeline {
    /// Blocks its thread at once.
    Blocked,
    /// Yields until the run's own stop began, then blocks its thread.
    BlockedAfterStop,
    /// Never blocks: it waits, yielding, as a run waiting on its batches does.
    Healthy,
}

fn blocked_run(
    stop: StopListener,
    provider: Arc<Provider>,
    batches: &[&str],
    pipeline: Pipeline,
) -> BlockedRun {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("run.ledger.json");
    let (ready_tx, ready) = std::sync::mpsc::channel::<()>();
    let (release, release_rx) = std::sync::mpsc::channel::<()>();
    let batches: Vec<String> = batches.iter().map(|b| (*b).to_string()).collect();
    let run_ledger = ledger.clone();
    let thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(run_stoppable(stop, |control: Arc<RunControl>| async move {
            control.set_ledger_file(run_ledger);
            for id in &batches {
                control.note_batch_submitted(id, provider.clone());
            }
            ready_tx.send(()).unwrap();
            match pipeline {
                Pipeline::Blocked => {}
                Pipeline::BlockedAfterStop => {
                    while !control.is_stopped() {
                        tokio::task::yield_now().await;
                    }
                }
                Pipeline::Healthy => {
                    std::future::pending::<()>().await;
                }
            }
            // The pipeline's thread never yields again until the test lets it go.
            let _ = release_rx.recv();
            Err(InspectError::Failed("released".to_string()))
        }));
        match result {
            Err(InspectError::Failed(_)) => Ok(()),
            Err(InspectError::StoppedByOperator(stopped)) => Err(Ended::Stopped(stopped)),
            Err(e) => Err(Ended::Other(format!("{e:?}"))),
            Ok(_) => Err(Ended::Other("finished".to_string())),
        }
    });
    ready.recv_timeout(Duration::from_secs(30)).unwrap();
    BlockedRun {
        ledger,
        ready,
        release,
        thread,
        _dir: dir,
    }
}

impl BlockedRun {
    /// The stop note in the failure report beside the run's ledger, as written.
    fn stop_note(&self) -> serde_json::Value {
        let (json, _md) = camerata_server::failure_report::paths_next_to(&self.ledger);
        let bytes = std::fs::read(&json).unwrap_or_else(|e| {
            panic!(
                "the forced exit wrote no stop note at {}: {e}",
                json.display()
            )
        });
        let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        report["operator_stop"].clone()
    }

    /// Let the pipeline go: once the forced exit took the stop over, the run's path returns the
    /// forced exit's record as its stop (in production the process is gone by then), and it is
    /// the note on disk.
    fn release_as_forced_stop(self) {
        let note = self.stop_note();
        let ended = self.release();
        let Err(Ended::Stopped(stopped)) = ended else {
            panic!("the run ended as the forced exit's stop: {ended:?}");
        };
        assert_eq!(
            serde_json::to_value(&stopped.report).unwrap(),
            note,
            "the run's path returned the forced record"
        );
    }

    fn release(self) -> Result<(), Ended> {
        let _ = self.ready.try_recv();
        let _ = self.release.send(());
        self.thread.join().unwrap()
    }
}

/// How a run that did not end on its pipeline's own error ended.
#[derive(Debug)]
enum Ended {
    Stopped(Box<crate::inspect_cmd::operator_stop::OperatorStopped>),
    Other(#[allow(dead_code)] String),
}

/// Wait (a bounded while) until the provider was asked `n` cancels.
fn until_asked(provider: &Provider, n: usize) {
    let end = Instant::now() + Duration::from_secs(30);
    while provider.asked().len() < n {
        assert!(
            Instant::now() < end,
            "the provider was asked {:?}",
            provider.asked()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn ids(v: &serde_json::Value) -> Vec<String> {
    let mut ids: Vec<String> = v
        .as_array()
        .unwrap_or_else(|| panic!("a list of batches: {v}"))
        .iter()
        .map(|b| {
            b.as_str()
                .or_else(|| b["batch_id"].as_str())
                .unwrap()
                .to_string()
        })
        .collect();
    ids.sort();
    ids
}

/// A window long enough that only a second signal forces the exit.
const LONG: ExitWindow = ExitWindow {
    total: Duration::from_secs(60),
    forced_share: Duration::from_secs(2),
    note_share: Duration::from_millis(500),
};

/// A short window: the forced exit's share starts 1 second after the first signal.
const SHORT: ExitWindow = ExitWindow {
    total: Duration::from_millis(2_500),
    forced_share: Duration::from_millis(1_500),
    note_share: Duration::from_millis(500),
};

#[test]
fn a_second_ctrl_c_cancels_the_live_batch_of_a_blocked_pipeline_before_it_exits() {
    let (stop, signals, exited) = listener(LONG);
    let provider = Provider::new(&[]);
    let run = blocked_run(
        stop,
        provider.clone(),
        &["msgbatch_live_0"],
        Pipeline::Blocked,
    );

    signals.send(StopSignal::Interrupt).unwrap();
    signals.send(StopSignal::Interrupt).unwrap();
    let code = exited
        .recv_timeout(Duration::from_secs(30))
        .expect("the second Ctrl+C ended the process");

    assert_eq!(code, EXIT_INTERRUPTED, "a second Ctrl+C exits with 130");
    assert_eq!(
        provider.asked(),
        vec!["msgbatch_live_0".to_string()],
        "the forced exit asked the provider to cancel the live batch"
    );
    let note = run.stop_note();
    assert_eq!(ids(&note["canceled"]), vec!["msgbatch_live_0".to_string()]);
    assert!(ids(&note["not_canceled"]).is_empty(), "{note}");
    assert_eq!(note["forced_exit"]["signal"], "Ctrl+C", "{note}");
    assert!(
        note["forced_exit"]["reason"]
            .as_str()
            .unwrap()
            .contains("second Ctrl+C"),
        "{note}"
    );
    run.release_as_forced_stop();
}

#[test]
fn when_the_window_runs_out_each_cancel_that_fails_or_never_answers_is_listed_by_id() {
    let (stop, signals, exited) = listener(SHORT);
    let provider = Provider::new(&[
        ("msgbatch_refused_0", Cancel::Refused),
        ("msgbatch_silent_0", Cancel::NeverAnswers),
    ]);
    let run = blocked_run(
        stop,
        provider.clone(),
        &["msgbatch_ok_0", "msgbatch_refused_0", "msgbatch_silent_0"],
        Pipeline::Blocked,
    );

    let sent = Instant::now();
    signals.send(StopSignal::Terminate).unwrap();
    let code = exited
        .recv_timeout(Duration::from_secs(30))
        .expect("the window ended the process");
    let took = sent.elapsed();

    assert_eq!(code, EXIT_TERMINATED, "SIGTERM exits with 143");
    assert!(
        took <= SHORT.total + Duration::from_millis(500),
        "the forced exit took {took:?}, past its {:?} window",
        SHORT.total
    );
    assert_eq!(
        provider.asked(),
        vec![
            "msgbatch_ok_0".to_string(),
            "msgbatch_refused_0".to_string(),
            "msgbatch_silent_0".to_string()
        ]
    );
    let note = run.stop_note();
    assert_eq!(ids(&note["canceled"]), vec!["msgbatch_ok_0".to_string()]);
    assert_eq!(
        ids(&note["not_canceled"]),
        vec![
            "msgbatch_refused_0".to_string(),
            "msgbatch_silent_0".to_string()
        ],
        "every cancel that failed or did not answer is listed by id: {note}"
    );
    assert_eq!(note["forced_exit"]["signal"], "SIGTERM", "{note}");
    run.release_as_forced_stop();
}

#[test]
fn a_cancel_the_stop_began_and_never_finished_is_asked_again_by_the_forced_exit() {
    let (stop, signals, exited) = listener(SHORT);
    let provider = Provider::new(&[("msgbatch_live_0", Cancel::FirstNeverAnswers)]);
    let run = blocked_run(
        stop,
        provider.clone(),
        &["msgbatch_live_0"],
        Pipeline::BlockedAfterStop,
    );

    signals.send(StopSignal::Interrupt).unwrap();
    let code = exited
        .recv_timeout(Duration::from_secs(30))
        .expect("the window ended the process");

    assert_eq!(code, EXIT_INTERRUPTED);
    assert_eq!(
        provider.asked(),
        vec!["msgbatch_live_0".to_string(), "msgbatch_live_0".to_string()],
        "the stop asked once and never heard back; the forced exit asked again"
    );
    let note = run.stop_note();
    assert_eq!(ids(&note["canceled"]), vec!["msgbatch_live_0".to_string()]);
    // Let go, the run's path returns the forced exit's record as its stop, without waiting on
    // its own unanswered cancel (in production the process is gone by then).
    let Err(Ended::Stopped(stopped)) = run.release() else {
        panic!("the run ended as the forced exit's stop");
    };
    assert_eq!(stopped.report.canceled, vec!["msgbatch_live_0".to_string()]);
    assert!(stopped.report.forced_exit.is_some());
}

/// Review of #697: a cancel the run's own stop already heard back on (here a refusal) is in the
/// forced note, though the stop's own report was never written; the run's path then returns the
/// forced record instead of writing a second one.
#[test]
fn a_cancel_the_stop_already_heard_back_on_is_in_the_forced_note() {
    let (stop, signals, exited) = listener(LONG);
    let provider = Provider::new(&[
        ("msgbatch_refused_0", Cancel::Refused),
        ("msgbatch_slow_0", Cancel::FirstNeverAnswers),
    ]);
    let run = blocked_run(
        stop,
        provider.clone(),
        &["msgbatch_ok_0", "msgbatch_refused_0", "msgbatch_slow_0"],
        Pipeline::Healthy,
    );

    signals.send(StopSignal::Interrupt).unwrap();
    until_asked(&provider, 3);
    signals.send(StopSignal::Interrupt).unwrap();
    let code = exited
        .recv_timeout(Duration::from_secs(30))
        .expect("the second Ctrl+C ended the process");

    assert_eq!(code, EXIT_INTERRUPTED);
    let note = run.stop_note();
    assert_eq!(
        ids(&note["canceled"]),
        vec!["msgbatch_ok_0".to_string(), "msgbatch_slow_0".to_string()],
        "{note}"
    );
    assert_eq!(
        ids(&note["not_canceled"]),
        vec!["msgbatch_refused_0".to_string()],
        "the refusal the stop heard is listed: {note}"
    );
    let Err(Ended::Stopped(stopped)) = run.release() else {
        panic!("the run ended as the forced exit's stop");
    };
    assert!(stopped.report.forced_exit.is_some(), "{:?}", stopped.report);
    assert_eq!(
        stopped.report.not_canceled[0].batch_id, "msgbatch_refused_0",
        "the run's path returns the forced record"
    );
}

/// Review of #697: a pipeline that unblocks while the forced exit is still canceling does not
/// write its own record or end the run before the forced exit's note is written.
#[test]
fn a_pipeline_that_unblocks_during_the_forced_exit_waits_for_its_note() {
    let window = ExitWindow {
        total: Duration::from_secs(3),
        forced_share: Duration::from_secs(2),
        note_share: Duration::from_millis(500),
    };
    let (stop, signals, exited) = listener(window);
    let provider = Provider::new(&[("msgbatch_silent_0", Cancel::NeverAnswers)]);
    let run = blocked_run(
        stop,
        provider.clone(),
        &["msgbatch_silent_0"],
        Pipeline::Blocked,
    );

    signals.send(StopSignal::Interrupt).unwrap();
    signals.send(StopSignal::Interrupt).unwrap();
    until_asked(&provider, 1);
    // The forced exit is waiting on the cancel; the pipeline thread comes back now.
    let ended = run.release();
    let Err(Ended::Stopped(stopped)) = ended else {
        panic!("the run ended as the forced exit's stop: {ended:?}");
    };
    assert!(
        stopped.report.forced_exit.is_some(),
        "the run's path waited for the forced record: {:?}",
        stopped.report
    );
    assert_eq!(
        stopped
            .report
            .not_canceled
            .iter()
            .map(|b| b.batch_id.as_str())
            .collect::<Vec<_>>(),
        vec!["msgbatch_silent_0"],
        "the unanswered cancel is listed by id"
    );
    assert!(stopped.failure_report.is_some(), "the note was written");
    assert_eq!(
        exited.recv_timeout(Duration::from_secs(30)).unwrap(),
        EXIT_INTERRUPTED
    );
}

/// A Ctrl+C during the forced exit's cancels ends them at once; the batch whose cancel had not
/// answered is still listed by id.
#[test]
fn one_more_ctrl_c_cuts_the_forced_cancels_short_and_still_lists_the_batch() {
    let (stop, signals, exited) = listener(LONG);
    let provider = Provider::new(&[("msgbatch_silent_0", Cancel::NeverAnswers)]);
    let run = blocked_run(
        stop,
        provider.clone(),
        &["msgbatch_silent_0"],
        Pipeline::Blocked,
    );

    signals.send(StopSignal::Interrupt).unwrap();
    signals.send(StopSignal::Interrupt).unwrap();
    until_asked(&provider, 1);
    let cut = Instant::now();
    signals.send(StopSignal::Interrupt).unwrap();
    let code = exited
        .recv_timeout(Duration::from_secs(30))
        .expect("the third Ctrl+C ended the process");

    assert_eq!(code, EXIT_INTERRUPTED);
    // Without the cut the cancel would hold the exit for the whole CANCEL_TIMEOUT (7 seconds).
    assert!(
        cut.elapsed() < camerata_server::operator_stop::CANCEL_TIMEOUT / 2,
        "the third Ctrl+C did not wait out the cancel: {:?}",
        cut.elapsed()
    );
    let note = run.stop_note();
    assert!(ids(&note["canceled"]).is_empty(), "{note}");
    assert_eq!(
        ids(&note["not_canceled"]),
        vec!["msgbatch_silent_0".to_string()],
        "{note}"
    );
    run.release_as_forced_stop();
}

/// The normal stop is unchanged: a pipeline that yields is stopped by [`run_stoppable`] itself,
/// which records the stop; the window's exit later neither cancels again nor rewrites the note.
#[test]
fn a_stop_that_finished_on_its_own_is_left_to_its_own_record() {
    let (stop, signals, exited) = listener(SHORT);
    let provider = Provider::new(&[("msgbatch_refused_0", Cancel::Refused)]);
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("run.ledger.json");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let run_ledger = ledger.clone();
    let run_provider = provider.clone();
    let result = rt.block_on(run_stoppable(stop, |control: Arc<RunControl>| async move {
        control.set_ledger_file(run_ledger);
        control.note_batch_submitted("msgbatch_ok_0", run_provider.clone());
        control.note_batch_submitted("msgbatch_refused_0", run_provider);
        signals.send(StopSignal::Interrupt).unwrap();
        std::future::pending::<Result<crate::inspect_cmd::InspectOutcome, InspectError>>().await
    }));
    let Err(InspectError::StoppedByOperator(stopped)) = result else {
        panic!("the run's own stop ended it: {result:?}");
    };
    assert_eq!(stopped.report.canceled, vec!["msgbatch_ok_0".to_string()]);
    let (json, _md) = camerata_server::failure_report::paths_next_to(&ledger);
    let before = std::fs::read(&json).unwrap();

    let code = exited
        .recv_timeout(Duration::from_secs(30))
        .expect("the window still ends the process");
    assert_eq!(code, EXIT_INTERRUPTED);
    assert_eq!(
        provider.asked(),
        vec![
            "msgbatch_ok_0".to_string(),
            "msgbatch_refused_0".to_string()
        ],
        "each batch was asked once, by the run's own stop"
    );
    assert_eq!(
        std::fs::read(&json).unwrap(),
        before,
        "the run's own record of the stop stands"
    );
    let note: serde_json::Value = serde_json::from_slice(&before).unwrap();
    assert!(note["operator_stop"]["forced_exit"].is_null(), "{note}");
    assert_eq!(
        ids(&note["operator_stop"]["not_canceled"]),
        vec!["msgbatch_refused_0".to_string()]
    );
}

/// Review of #697: a listener that panics after it took the stop over still exits the process
/// with the stop's code; the run waiting on its record is never left running for good.
#[test]
fn a_forced_exit_that_panics_still_exits_with_the_stop_code() {
    let (stop, signals, exited) = listener(LONG);
    let provider = Provider::new(&[("msgbatch_broken_0", Cancel::Panics)]);
    let run = blocked_run(
        stop,
        provider.clone(),
        &["msgbatch_broken_0"],
        Pipeline::Blocked,
    );

    signals.send(StopSignal::Interrupt).unwrap();
    signals.send(StopSignal::Terminate).unwrap();
    let code = exited
        .recv_timeout(Duration::from_secs(30))
        .expect("the listener still ended the process");
    assert_eq!(code, EXIT_TERMINATED, "the second signal's code");
    // The run's thread waits on a record that never comes; in production the exit ended it.
    let _ = run.release;
    drop(run.thread);
}
