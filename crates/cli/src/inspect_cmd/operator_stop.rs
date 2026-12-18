//! Ctrl+C, SIGTERM and SIGHUP on `camerata inspect` (#583, #851).
//!
//! The first SIGINT, SIGTERM or SIGHUP (the terminal was closed) stops the run the way the app's stop does, with the one server
//! function both call ([`camerata_server::operator_stop::RunControl::stop`]): no new part is sent,
//! every live batch is canceled at the provider, and what finished is already saved in the run
//! folder. The failure report beside the ledger records the stop and every batch that could not be
//! canceled, by id. The command exits with [`EXIT_INTERRUPTED`] (130) after Ctrl+C, with
//! [`EXIT_TERMINATED`] (143) after SIGTERM and with [`EXIT_HANGUP`] (129) after SIGHUP, the codes a
//! shell gives a process those signals end,
//! and `--resume` runs what remains (owner's binding answer, 2026-11-30).
//!
//! The process is gone within [`STOP_EXIT_WINDOW`] (10 seconds) of the first signal: each cancel
//! has [`camerata_server::operator_stop::CANCEL_TIMEOUT`], and should the stop still not be done
//! (a pipeline thread that never yields), the listener's own thread exits with the same code. A
//! second Ctrl+C while the stop is at work exits sooner with 130 (a second SIGTERM with 143, a
//! second SIGHUP with 129).
//! Either forced exit first cancels the live batches it can reach and writes a stop note, within
//! the window (#697, `operator_stop/listener.rs`).

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use camerata_server::operator_stop::{run_until_stopped, Ended, RunControl, StopReport};

use super::{InspectError, InspectOutcome};

mod hangup;
mod listener;
pub use listener::{
    spawn_stop_listener, RunReach, StopListener, StopSource, FORCED_EXIT_SHARE, NOTE_SHARE,
};

/// The exit code when the operator stopped the run with Ctrl+C (SIGINT), and when a second Ctrl+C
/// exited at once: 128 + 2, the shell's code for SIGINT. What finished is saved and `--resume`
/// accepts the run.
pub const EXIT_INTERRUPTED: i32 = 130;

/// The exit code when the operator stopped the run with SIGTERM: 128 + 15, the shell's code for
/// SIGTERM. What finished is saved and `--resume` accepts the run.
pub const EXIT_TERMINATED: i32 = 143;

/// The exit code when the run was stopped by SIGHUP (#851), which a terminal sends when it is
/// closed: 128 + 1, the shell's code for SIGHUP. The stop is SIGTERM's: what finished is saved,
/// every live batch is canceled or listed by id and `--resume` accepts the run.
pub const EXIT_HANGUP: i32 = 129;

/// The longest the process lives after the first Ctrl+C, SIGTERM or SIGHUP. The stop's cancels are each
/// bounded well inside it ([`camerata_server::operator_stop::CANCEL_TIMEOUT`]); in its last
/// [`FORCED_EXIT_SHARE`] the listener's thread cancels what the stop left and exits the process
/// itself.
pub const STOP_EXIT_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);

/// Which signal stopped the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopSignal {
    /// SIGINT: Ctrl+C.
    Interrupt,
    /// SIGTERM.
    Terminate,
    /// SIGHUP: the terminal the command ran in was closed (#851).
    Hangup,
}

impl StopSignal {
    /// The process exit code for a run this signal stopped.
    pub fn exit_code(self) -> i32 {
        match self {
            StopSignal::Interrupt => EXIT_INTERRUPTED,
            StopSignal::Terminate => EXIT_TERMINATED,
            StopSignal::Hangup => EXIT_HANGUP,
        }
    }

    /// The signal's name for the operator.
    pub fn name(self) -> &'static str {
        match self {
            StopSignal::Interrupt => "Ctrl+C",
            StopSignal::Terminate => "SIGTERM",
            StopSignal::Hangup => "SIGHUP",
        }
    }
}

/// What a stopped run tells the operator.
#[derive(Debug, Clone)]
pub struct OperatorStopped {
    /// The signal that stopped the run; it picks the exit code.
    pub signal: StopSignal,
    pub report: StopReport,
    /// The saved run `--resume` takes, when the run had a folder by the time of the stop.
    pub run_id: Option<String>,
    /// The failure report the stop was written into, when it could be.
    pub failure_report: Option<PathBuf>,
}

impl std::fmt::Display for OperatorStopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "STOPPED BY THE OPERATOR ({}). No further part was sent, and {} live batch(es) were \
             canceled at the provider.",
            self.signal.name(),
            self.report.canceled.len()
        )?;
        for b in &self.report.not_canceled {
            write!(
                f,
                "\nbatch {} could NOT be canceled ({}); it may still run and be billed. Cancel it \
                 in the Anthropic console.",
                b.batch_id, b.error
            )?;
        }
        if let Some(path) = &self.failure_report {
            write!(f, "\nfailure report: {}", path.display())?;
        }
        match &self.run_id {
            Some(id) => write!(
                f,
                "\nWhat finished is saved. camerata inspect --resume {id} runs what remains."
            ),
            None => write!(
                f,
                "\nThe run stopped before its run folder was made; start it again."
            ),
        }
    }
}

/// Run `pipeline` on a fresh run control until it finishes or `stop` resolves with the signal that
/// stopped it. A stop cancels the live batches, records itself in the failure report and ends as
/// [`InspectError::StoppedByOperator`]. When `stop` is the real listener ([`spawn_stop_listener`]),
/// the run's control is handed to it, so its forced exit can cancel the live batches even while
/// `pipeline` blocks this thread (#697).
pub async fn run_stoppable<F, Fut>(
    stop: impl StopSource,
    pipeline: F,
) -> Result<InspectOutcome, InspectError>
where
    F: FnOnce(Arc<RunControl>) -> Fut,
    Fut: Future<Output = Result<InspectOutcome, InspectError>>,
{
    let (stop, reach) = stop.into_parts();
    let control = Arc::new(RunControl::new());
    if let Some(reach) = &reach {
        reach.attach(&control);
    }
    let signal = std::sync::Mutex::new(StopSignal::Interrupt);
    let heard = async {
        let s = stop.await;
        *signal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = s;
    };
    // A forced exit that took the stop over ends the run here once it recorded the stop, even
    // while the run's own stop still waits on a cancel (#697).
    let forced = async {
        match &reach {
            Some(reach) => reach.forced_done().await,
            None => std::future::pending().await,
        }
    };
    let ended = tokio::select! {
        biased;
        ended = run_until_stopped(&control, pipeline(control.clone()), heard) => ended,
        done = forced => return Err(forced_stop(&control, done)),
    };
    // From here this path records the stop itself, unless the forced exit claimed it first: then
    // it waits for the forced exit's record and returns that (the process ends with it).
    if let Some(reach) = &reach {
        if !reach.settle() {
            let done = reach.forced_done().await;
            return Err(forced_stop(&control, done));
        }
    }
    match ended {
        Ended::Finished(result) => result,
        Ended::Stopped(report) => {
            let failure_report = control.ledger_file().and_then(|ledger| {
                match camerata_server::failure_report::write_operator_stop(&ledger, &report) {
                    Ok(paths) => paths.map(|(json, _md)| json),
                    Err(e) => {
                        crate::errln!("camerata inspect: could not record the stop: {e}");
                        None
                    }
                }
            });
            // The run last attached, even when its folder was already let go (a recheck's re-ask
            // releases it as it ends).
            let run_id = control.last_run_id();
            // The run's folder is let go, so a resume (even in this same process) can open it.
            control.release_store();
            let signal = *signal
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Err(InspectError::StoppedByOperator(Box::new(OperatorStopped {
                signal,
                report,
                run_id,
                failure_report,
            })))
        }
    }
}

/// The stop the listener's forced exit recorded, as this run's end (#697).
fn forced_stop(control: &RunControl, done: listener::ForcedDone) -> InspectError {
    control.release_store();
    InspectError::StoppedByOperator(Box::new(OperatorStopped {
        signal: done.signal,
        report: done.report,
        run_id: control.last_run_id(),
        failure_report: done.failure_report,
    }))
}
