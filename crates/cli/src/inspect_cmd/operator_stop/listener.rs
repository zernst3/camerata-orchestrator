//! The stop listener (#583) and its forced exit (#697).
//!
//! The listener hears SIGINT, SIGTERM and SIGHUP (#851) on a thread of its own, with its own runtime, so it works
//! even while the pipeline's thread is blocked. The first signal starts the stop
//! ([`super::run_stoppable`] calls [`RunControl::stop`]). From then on the listener's thread ends
//! the process itself: at once on a second signal, else when the stop has not finished near the end
//! of [`STOP_EXIT_WINDOW`].
//!
//! Before that forced exit the listener cancels, from its own thread, every live batch it can
//! reach through the run's control ([`RunControl::cancel_reachable`]), each within the time left
//! in the window, and writes a stop note to the failure report: the signal, why the exit was
//! forced, every batch canceled and every batch NOT canceled, by id. A blocked pipeline thread so
//! never leaves a batch running and billing unrecorded after the process is gone. The window is
//! never widened: the forced exit's own work fits inside it, and one more signal cuts its cancels
//! short. Exactly one path records the stop ([`RunReach`]): the run's own once its stop ended, or
//! the forced exit once it took the stop over first; the run's path then returns that record.

use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use camerata_server::operator_stop::{ForcedExit, RunControl, StopReport, CANCEL_TIMEOUT};
use tokio::time::Instant;

use super::{OperatorStopped, StopSignal, STOP_EXIT_WINDOW};

/// The last part of [`STOP_EXIT_WINDOW`] the forced exit keeps for itself when the stop has not
/// finished: its cancels and its note run in these two seconds, so the process is still gone
/// within the window. The normal stop's own cancels end well before it
/// ([`camerata_server::operator_stop::CANCEL_TIMEOUT`], 7 seconds).
pub const FORCED_EXIT_SHARE: Duration = Duration::from_secs(2);

/// The end of the window kept for writing the stop note after the forced exit's cancels.
pub const NOTE_SHARE: Duration = Duration::from_millis(500);

/// The window a listener works in: how long the process lives after the first signal, the last
/// part of it the forced exit keeps for its cancels and the end of that kept for the note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExitWindow {
    pub total: Duration,
    pub forced_share: Duration,
    pub note_share: Duration,
}

impl ExitWindow {
    /// The command line's window: [`STOP_EXIT_WINDOW`], [`FORCED_EXIT_SHARE`], [`NOTE_SHARE`].
    pub const PRODUCTION: ExitWindow = ExitWindow {
        total: STOP_EXIT_WINDOW,
        forced_share: FORCED_EXIT_SHARE,
        note_share: NOTE_SHARE,
    };
}

/// The run a listener's forced exit reaches, and which path records its stop. Exactly one does:
/// [`super::run_stoppable`] once its own stop ended ([`Self::settle`]), or the forced exit once it
/// claimed the run before that ([`Self::claim`]). A run whose stop the forced exit claimed waits
/// for the forced exit's record ([`Self::forced_done`]) instead of writing its own, so the process
/// is never ended by the run's path while the forced exit is still canceling. The control is held
/// weakly: once the run is gone there is nothing left to cancel.
#[derive(Clone)]
pub struct RunReach {
    state: Arc<Mutex<Reach>>,
    done: Arc<tokio::sync::watch::Sender<Option<ForcedDone>>>,
}

impl Default for RunReach {
    fn default() -> Self {
        Self {
            state: Arc::default(),
            done: Arc::new(tokio::sync::watch::Sender::new(None)),
        }
    }
}

#[derive(Default)]
struct Reach {
    control: Option<Weak<RunControl>>,
    phase: Phase,
}

/// Who records the run's stop.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Not decided yet.
    #[default]
    Running,
    /// The run's own path ([`super::run_stoppable`]).
    Settled,
    /// The listener's forced exit.
    Forced,
}

/// What the forced exit recorded: the run's path returns it as the stop.
#[derive(Debug, Clone)]
pub(crate) struct ForcedDone {
    pub signal: StopSignal,
    pub report: StopReport,
    pub failure_report: Option<std::path::PathBuf>,
}

impl RunReach {
    fn lock(&self) -> std::sync::MutexGuard<'_, Reach> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The run `control` runs is the one a forced exit cancels for.
    pub(crate) fn attach(&self, control: &Arc<RunControl>) {
        let mut reach = self.lock();
        reach.control = Some(Arc::downgrade(control));
        reach.phase = Phase::Running;
    }

    /// The run's own path ended (finished, or its stop ended) and records the stop itself: true.
    /// False when the forced exit claimed the stop first; the run's path then waits for
    /// [`Self::forced_done`] and records nothing.
    pub(crate) fn settle(&self) -> bool {
        let mut reach = self.lock();
        match reach.phase {
            Phase::Running | Phase::Settled => {
                reach.phase = Phase::Settled;
                true
            }
            Phase::Forced => false,
        }
    }

    /// The forced exit takes the stop over: the run's control, while the run lives and its own
    /// path has not settled. `None` leaves the stop to the run's path.
    fn claim(&self) -> Option<Arc<RunControl>> {
        let mut reach = self.lock();
        if reach.phase != Phase::Running {
            return None;
        }
        let control = reach.control.as_ref().and_then(Weak::upgrade)?;
        reach.phase = Phase::Forced;
        Some(control)
    }

    /// The forced exit recorded the stop.
    fn finish(&self, done: ForcedDone) {
        self.done.send_replace(Some(done));
    }

    /// The forced exit's record, once it is written (never, unless it claimed the stop).
    pub(crate) async fn forced_done(&self) -> ForcedDone {
        let mut rx = self.done.subscribe();
        let done = match rx.wait_for(Option::is_some).await {
            Ok(done) => done.clone(),
            Err(_) => None,
        };
        match done {
            Some(done) => done,
            None => std::future::pending().await,
        }
    }
}

/// What [`spawn_stop_listener`] returns: the future of the first signal (await it, or hand the
/// whole listener to [`super::run_stoppable`] so a forced exit can reach the run's batches).
pub struct StopListener {
    signal: Pin<Box<dyn Future<Output = StopSignal> + Send>>,
    reach: RunReach,
}

impl IntoFuture for StopListener {
    type Output = StopSignal;
    type IntoFuture = Pin<Box<dyn Future<Output = StopSignal> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        self.signal
    }
}

/// What [`super::run_stoppable`] takes as its stop: any future of the stopping signal (a test's
/// own), or the real [`StopListener`], whose forced exit then reaches the run's control. A
/// listener wrapped in another future is only a future of the signal here: its forced exit
/// reaches no run (see [`spawn_stop_listener`]).
pub trait StopSource {
    type Signal: Future<Output = StopSignal>;

    /// The signal's future, and where to attach the run's control for a forced exit, if anywhere.
    fn into_parts(self) -> (Self::Signal, Option<RunReach>);
}

impl<F: Future<Output = StopSignal>> StopSource for F {
    type Signal = F;

    fn into_parts(self) -> (Self::Signal, Option<RunReach>) {
        (self, None)
    }
}

impl StopSource for StopListener {
    type Signal = Pin<Box<dyn Future<Output = StopSignal> + Send>>;

    fn into_parts(self) -> (Self::Signal, Option<RunReach>) {
        (self.signal, Some(self.reach))
    }
}

/// The signals a listener hears: the operating system's in production, a test's own in tests.
pub(crate) trait SignalSource {
    /// The next signal, and which it was.
    async fn next(&mut self) -> StopSignal;
}

/// Start listening for SIGINT, SIGTERM and SIGHUP now, on a thread of its own with its own runtime, and
/// return the listener, whose future resolves on the first one, with which it was. The listener is
/// installed before this returns, so a Ctrl+C at any moment from here on is the operator's stop,
/// never the default kill. From the first signal on, the listener's thread itself ends the
/// process: on a second signal (130 for Ctrl+C, 143 for SIGTERM, 129 for SIGHUP), else near the end of
/// [`STOP_EXIT_WINDOW`] with the first one's code when the stop has not finished. Before either
/// exit it cancels the live batches it can reach and writes a stop note (see the module docs).
/// Both work even while the pipeline's own thread is blocked or the stop is slow to finish.
///
/// Hand the listener itself to [`super::run_stoppable`]. A caller that wraps it in another
/// future first (`async { listener.await }`, a `select!` on it) passes only the first signal:
/// that future is a [`StopSource`] too (any future of the signal is), but it carries no reach to
/// the run, so the forced exit then cancels nothing and writes no note, as before #697.
///
/// If the listener cannot be set up (no thread, no signal handler), the returned future never
/// resolves: a run must not stop because a handler could not be installed.
pub fn spawn_stop_listener() -> StopListener {
    spawn_listener(Signals::install, ExitWindow::PRODUCTION, |code| {
        std::process::exit(code)
    })
}

/// [`spawn_stop_listener`] with its seams given: `install` sets the signals up on the listener's
/// thread (`None` when it cannot), `window` is the exit window, and `exit` ends the process with a
/// code (a test's own records it instead; the listener's thread ends after it returns).
pub(crate) fn spawn_listener<S, I, E>(install: I, window: ExitWindow, exit: E) -> StopListener
where
    S: SignalSource,
    I: FnOnce() -> Option<S> + Send + 'static,
    E: Fn(i32) + Send + 'static,
{
    let (first_tx, first_rx) = tokio::sync::oneshot::channel::<StopSignal>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
    let reach = RunReach::default();
    let thread_reach = reach.clone();
    let spawned = std::thread::Builder::new()
        .name("camerata-stop-signal".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let _ = ready_tx.send(false);
                return;
            };
            // The code to exit with, once a signal was heard (0 before). Should the listener panic
            // after that (a cancel implementation that panics, say), the process still exits
            // with it: a run whose stop the forced exit took over waits for the forced exit, and
            // must not be left waiting for good.
            let heard = std::sync::atomic::AtomicI32::new(0);
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                rt.block_on(async {
                    let Some(signals) = install() else {
                        let _ = ready_tx.send(false);
                        return None;
                    };
                    let _ = ready_tx.send(true);
                    Some(listen(signals, first_tx, &thread_reach, window, &heard).await)
                })
            }));
            match ran {
                Ok(Some(code)) => exit(code),
                Ok(None) => {}
                Err(_panic) => {
                    let code = heard.load(std::sync::atomic::Ordering::SeqCst);
                    if code != 0 {
                        say_blocking(
                            "camerata inspect: the stop failed; exiting. Check the provider \
                             console for batches"
                                .to_string(),
                            window.note_share,
                        );
                        exit(code);
                    }
                }
            }
        });
    // Wait until the handlers are in place (milliseconds), so nothing after this line can be
    // killed by a Ctrl+C the listener does not see yet.
    let ready = spawned.is_ok()
        && ready_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or(false);
    if !ready {
        crate::errln!(
            "camerata inspect: Ctrl+C could not be set up to stop this run cleanly; it runs on"
        );
    }
    StopListener {
        signal: Box::pin(async move {
            match first_rx.await {
                Ok(signal) => signal,
                Err(_) => std::future::pending::<StopSignal>().await,
            }
        }),
        reach,
    }
}

/// Why the listener ends the process itself.
#[derive(Debug, Clone, Copy)]
enum Forced {
    /// A second signal came while the stop was at work.
    Again(StopSignal),
    /// The stop had not finished near the end of the window.
    Window,
}

/// The listener's whole life: wait for the first signal and pass it on, then wait for a second
/// one or the forced exit's share of the window, cancel what it can reach and note the stop, and
/// return the code to exit with.
async fn listen<S: SignalSource>(
    mut signals: S,
    first_tx: tokio::sync::oneshot::Sender<StopSignal>,
    reach: &RunReach,
    window: ExitWindow,
    heard: &std::sync::atomic::AtomicI32,
) -> i32 {
    let first = signals.next().await;
    heard.store(first.exit_code(), std::sync::atomic::Ordering::SeqCst);
    let first_at = Instant::now();
    let deadline = first_at + window.total;
    let _ = first_tx.send(first);
    // Printed without waiting for it: a pipeline thread blocked while it holds the stderr lock
    // must not keep the listener from hearing the next signal or the window's end.
    drop(tokio::task::spawn_blocking(|| {
        crate::errln!(
            "camerata inspect: stopping. No further part is sent and the live batches are being \
             canceled. Press Ctrl+C again to exit sooner; the live batches are canceled first."
        );
    }));
    let forced = tokio::select! {
        second = signals.next() => Forced::Again(second),
        () = tokio::time::sleep_until(deadline - window.forced_share.min(window.total)) => {
            Forced::Window
        }
    };
    let code = match forced {
        Forced::Again(second) => second.exit_code(),
        Forced::Window => first.exit_code(),
    };
    heard.store(code, std::sync::atomic::Ordering::SeqCst);
    forced_exit(&mut signals, first, forced, reach, deadline, window).await;
    code
}

/// The forced exit's own work, all of it done by `deadline`: take the stop over from the run's
/// path, cancel every batch the run's control still holds, each within the time left, write the
/// stop note and hand it to the run's path. A cancel that fails or does not answer in time is
/// listed by id, never skipped. One more signal cuts the cancels short; the batches whose cancel
/// had not answered are still listed. When the run's own path already settled the stop (or there
/// is no run), it is left to that path, as before #697.
async fn forced_exit<S: SignalSource>(
    signals: &mut S,
    first: StopSignal,
    forced: Forced,
    reach: &RunReach,
    deadline: Instant,
    window: ExitWindow,
) {
    let Some(control) = reach.claim() else {
        match forced {
            Forced::Again(_) => {
                say(
                    "camerata inspect: exiting at once; check the provider console for batches"
                        .to_string(),
                    (Instant::now() + window.note_share).min(deadline),
                )
                .await;
            }
            Forced::Window => {
                // Printed in the window's last moments and never waited on past its end.
                let print_at = deadline.checked_sub(window.note_share).unwrap_or(deadline);
                tokio::time::sleep_until(print_at).await;
                say(
                    format!(
                        "camerata inspect: the stop did not finish within {} seconds; exiting. \
                         What finished is saved; check the provider console for batches",
                        window.total.as_secs()
                    ),
                    deadline,
                )
                .await;
                tokio::time::sleep_until(deadline).await;
            }
        }
        return;
    };
    let reason = match forced {
        Forced::Again(second) => format!("a second {} while the stop was at work", second.name()),
        Forced::Window => format!(
            "still at work {} seconds after the signal",
            window
                .total
                .saturating_sub(window.forced_share)
                .as_secs_f64()
        ),
    };
    let cancel_by = deadline
        .checked_sub(window.note_share)
        .unwrap_or_else(Instant::now);
    let within = cancel_by
        .saturating_duration_since(Instant::now())
        .min(CANCEL_TIMEOUT);
    // Nothing is printed before the cancels: a pipeline thread blocked on stderr must not hold
    // them up.
    let mut report = control
        .cancel_reachable(within, async {
            signals.next().await;
        })
        .await;
    report.forced_exit = Some(ForcedExit {
        signal: first.name().to_string(),
        reason: reason.clone(),
    });
    let failure_report = match control.ledger_file() {
        Some(ledger) => write_note(ledger, report.clone(), deadline).await,
        None => None,
    };
    // The run's path returns this record and exits with its signal's code, the same code the
    // listener exits with (the second signal's, when one forced the exit).
    let exit_signal = match forced {
        Forced::Again(second) => second,
        Forced::Window => first,
    };
    reach.finish(ForcedDone {
        signal: exit_signal,
        report: report.clone(),
        failure_report: failure_report.clone(),
    });
    let stopped = OperatorStopped {
        signal: exit_signal,
        report,
        run_id: control.last_run_id(),
        failure_report,
    };
    say(
        format!("camerata inspect: the stop did not finish ({reason}); exiting.\n{stopped}"),
        deadline,
    )
    .await;
}

/// Print `line` on stderr from a blocking thread, waiting for it no later than `by`. A pipeline
/// thread blocked while it holds the stderr lock must not hold the process past its window: the
/// line is then lost, the exit is not.
async fn say(line: String, by: Instant) {
    let print = tokio::task::spawn_blocking(move || crate::errln!("{line}"));
    let _ = tokio::time::timeout_at(by, print).await;
}

/// [`say`] off the runtime: print `line` from a thread of its own and wait for it at most `wait`.
fn say_blocking(line: String, wait: Duration) {
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let printed = std::thread::Builder::new()
        .name("camerata-stop-print".to_string())
        .spawn(move || {
            crate::errln!("{line}");
            let _ = done_tx.send(());
        });
    if printed.is_ok() {
        let _ = done_rx.recv_timeout(wait);
    }
}

/// Write the stop note into the failure report beside `ledger`, giving up at `deadline` (a disk
/// that hangs must not keep the process past its window). The JSON file's path when written.
async fn write_note(
    ledger: std::path::PathBuf,
    report: StopReport,
    deadline: Instant,
) -> Option<std::path::PathBuf> {
    let write = tokio::task::spawn_blocking(move || {
        camerata_server::failure_report::write_operator_stop(&ledger, &report)
    });
    let problem = match tokio::time::timeout_at(deadline, write).await {
        Ok(Ok(Ok(paths))) => return paths.map(|(json, _md)| json),
        Ok(Ok(Err(e))) => format!("camerata inspect: could not record the stop: {e}"),
        Ok(Err(e)) => format!("camerata inspect: could not record the stop: {e}"),
        Err(_elapsed) => {
            "camerata inspect: the stop note was not written before the exit window ended"
                .to_string()
        }
    };
    say(problem, deadline).await;
    None
}

/// The signals the stop listens for: SIGINT, SIGTERM and SIGHUP, every delivery. SIGHUP is what a
/// terminal sends when it is closed; left to its default it would end the process with no stop,
/// so the live batches would keep running and billing unrecorded (#851).
struct Signals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    /// `None` when SIGHUP was ignored at start (`nohup`): it stays ignored.
    #[cfg(unix)]
    hangup: Option<tokio::signal::unix::Signal>,
    /// The standard streams that were terminals at start, pointed at `/dev/null` on the first
    /// SIGHUP: the terminal is gone and a print to it would panic.
    #[cfg(unix)]
    terminals: super::hangup::TerminalStreams,
    #[cfg(unix)]
    quieted: bool,
}

impl Signals {
    /// Install the handlers; `None` when Ctrl+C's or SIGTERM's cannot be. A SIGHUP handler that
    /// cannot be installed leaves those two in place and says hang-up handling is off (#944).
    fn install() -> Option<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{signal, SignalKind};
            Self::install_with(
                || signal(SignalKind::hangup()),
                |line| crate::errln!("{line}"),
            )
        }
        #[cfg(not(unix))]
        {
            Some(Self {})
        }
    }

    /// [`Self::install`] with its SIGHUP registration given (a test's own fails on purpose), and
    /// where the line saying hang-up handling is off goes.
    #[cfg(unix)]
    fn install_with(
        hangup: impl FnOnce() -> std::io::Result<tokio::signal::unix::Signal>,
        warn: impl FnOnce(String),
    ) -> Option<Self> {
        use tokio::signal::unix::{signal, SignalKind};
        // Read before any handler is installed: the streams while they are still terminals,
        // and SIGHUP's disposition before tokio's handler would replace an ignored one.
        let terminals = super::hangup::TerminalStreams::now();
        let hangup = if super::hangup::ignored_at_start() {
            None
        } else {
            match hangup() {
                Ok(hangup) => Some(hangup),
                // Ctrl+C and SIGTERM still stop the run cleanly; only a closed terminal does not.
                Err(e) => {
                    warn(super::hangup::off_line(&e));
                    None
                }
            }
        };
        Some(Self {
            interrupt: signal(SignalKind::interrupt()).ok()?,
            terminate: signal(SignalKind::terminate()).ok()?,
            hangup,
            terminals,
            quieted: false,
        })
    }
}

impl SignalSource for Signals {
    async fn next(&mut self) -> StopSignal {
        #[cfg(unix)]
        {
            let hangup = self.hangup.as_mut();
            let heard = tokio::select! {
                Some(()) = self.interrupt.recv() => StopSignal::Interrupt,
                Some(()) = self.terminate.recv() => StopSignal::Terminate,
                Some(()) = async move {
                    match hangup {
                        Some(hangup) => hangup.recv().await,
                        None => std::future::pending().await,
                    }
                } => StopSignal::Hangup,
                else => std::future::pending::<StopSignal>().await,
            };
            // Before the signal is handed on: every print of the stop after this is safe.
            if heard == StopSignal::Hangup && !self.quieted {
                self.quieted = true;
                self.terminals.quiet();
            }
            heard
        }
        #[cfg(not(unix))]
        {
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await;
            }
            StopSignal::Interrupt
        }
    }
}

#[cfg(test)]
#[path = "listener_tests.rs"]
mod tests;
