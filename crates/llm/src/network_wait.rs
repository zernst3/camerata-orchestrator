//! The long wait for the network (#582): a short blip costs minutes, not the run.
//!
//! The transport's own retries ([`crate::retry`], 2, 8 and 30 seconds within a one-minute budget)
//! clear a dropped packet or a brief provider hiccup. A local network that is gone for a few
//! minutes outlasts them, and before this wait every call in flight then failed, the outage stop
//! fired, and the run ended with the remaining repos unread.
//!
//! [`NetworkWait::run`] sits above those retries. When a call still fails with a dropped
//! connection (a failed connect or a lost connection, no HTTP answer:
//! [`crate::failure::is_dropped_connection`]), it waits [`NETWORK_WAIT_STEPS`] (30 seconds,
//! then 1, 2, 4 and 8 minutes, [`NETWORK_WAIT_TOTAL`] in all, about 15 minutes) and sends the SAME
//! request again each time. Owner's binding answer, 2026-11-30.
//!
//! * Only a dropped connection waits. A stalled stream and a reply that timed out reached the
//!   provider and may be billed (the transport retries a stall once, no more), and a 5xx is the
//!   provider answering: each comes back at once and counts toward the outage streak.
//! * Only [`FailureClass::Transport`] waits. An auth or billing failure never waits (waiting does
//!   not fix a key or a balance), and it stops every other call's wait at its next step: one auth
//!   failure ends the run at once, so a waiting call must not send again after it.
//! * A rate limit, a content failure and anything else come back unchanged: their own runners
//!   pace or record them.
//! * When the wait runs out, the error is tagged [`NetworkWaitExhausted`] with the instant the
//!   call started. The run's health record (the server's `RunHealth`, the one count of real calls
//!   that succeeded: a reply replayed from the run's journal is not one) decides: no real call
//!   succeeded since that instant, so the network is down for the whole run and the outage stop
//!   trips at once; one did, so this request alone is failing and it counts toward the usual
//!   outage streak. This wait keeps no count of its own: a replay answers through it without the
//!   network.
//! * [`NetworkWait::stop`] ends every wait at its next step (an auth failure seen here, or an
//!   operator stop), so a stopped run never sends again from a waiting call.
//!
//! Every wait sleeps through the process sleeper ([`crate::retry`]), so a test installs a
//! virtual clock with `set_process_sleeper` and an hour of outage passes in milliseconds.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::failure::{classify_error, AttemptRecord, FailureClass};
use crate::retry::{
    Attempt, Failure, GiveUp, Moment, Outcome, ProcessSleeper, RetryControl, RetryPolicy,
    RetryReason, Sleeper,
};

// The waits between sends of a request whose network is down live with every other wait table
// in the one retry policy ([`crate::retry::RetryPolicy::NETWORK_WAIT`], #284).
pub use crate::retry::NETWORK_WAIT_STEPS;

/// The longest one request waits for the network, in all, before the run's outage stop: 15
/// and a half minutes ("about 15 minutes" in the owner's words).
pub const NETWORK_WAIT_TOTAL: Duration = Duration::from_secs(30 + 15 * 60);

/// The tag on an error whose request waited [`NETWORK_WAIT_TOTAL`] for the network and still
/// failed. The run's health record trips the outage stop on it unless a real call succeeded
/// since [`Self::started`]. It is anyhow context over the last transport error, so the typed
/// failure inside (its class, its attempts) still reads through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkWaitExhausted {
    /// How long the request waited, in all.
    pub waited: Duration,
    /// When the call started (its first send).
    pub started: Instant,
}

impl std::fmt::Display for NetworkWaitExhausted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the model provider could not be reached for {} minutes",
            self.waited.as_secs() / 60
        )
    }
}

/// True when `e` carries the [`NetworkWaitExhausted`] tag anywhere in its chain.
pub fn is_network_wait_exhausted(e: &anyhow::Error) -> bool {
    network_wait_exhausted_of(e).is_some()
}

/// The [`NetworkWaitExhausted`] tag in `e`'s chain, if any.
pub fn network_wait_exhausted_of(e: &anyhow::Error) -> Option<&NetworkWaitExhausted> {
    e.downcast_ref::<NetworkWaitExhausted>()
}

tokio::task_local! {
    /// The stop flag of the [`NetworkWait`] whose send runs in this task ([`NetworkWait::run`]).
    static SEND_STOP: Arc<AtomicBool>;
}

/// True when the send running in this task belongs to a wait that was stopped. The transport's
/// own quick retries ([`crate::retry`]) read it after each of their sleeps, so a stop that lands
/// between two of them sends nothing more (#583). False outside [`NetworkWait::run`].
pub(crate) fn send_stopped() -> bool {
    SEND_STOP
        .try_with(|s| s.load(Ordering::SeqCst))
        .unwrap_or(false)
}

/// `d` in the operator's words: whole minutes when it is one, else seconds.
pub(crate) fn spoken_wait(d: Duration) -> String {
    let secs = d.as_secs();
    if secs > 0 && secs.is_multiple_of(60) {
        let m = secs / 60;
        format!("{m} minute{}", if m == 1 { "" } else { "s" })
    } else {
        format!("{secs} second{}", if secs == 1 { "" } else { "s" })
    }
}

/// The run's shared wait: one per run, handed to every seam that sends a request.
#[derive(Debug, Default)]
pub struct NetworkWait {
    /// Shared with each send in flight ([`send_stopped`]).
    stopped: Arc<AtomicBool>,
    /// Wakes every call asleep in a network step when the wait is stopped.
    wake: tokio::sync::Notify,
}

impl NetworkWait {
    pub fn new() -> Self {
        Self::default()
    }

    /// End every wait at its next step. A waiting request then returns its last error and sends
    /// nothing more.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        // A call already asleep in a step wakes at once: a stopped run never
        // sits out the rest of an 8 minute step.
        self.wake.notify_waiters();
    }

    /// Resolves once the wait is stopped (at once if it already is): a wait of its own (the agent
    /// finder's network steps) races this so a stop wakes it mid-step.
    pub async fn until_stopped(&self) {
        loop {
            let woken = self.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            if self.is_stopped() {
                return;
            }
            woken.await;
        }
    }

    /// True once [`Self::stop`] was called or an auth or billing failure came through.
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Run `attempt` (one send of the same request), waiting for the network as the module docs
    /// say. `may_retry` is asked after a transport failure, before any wait: `false` returns the
    /// error at once (a streamed reply that already delivered text, which a second send would
    /// deliver again).
    pub async fn run<T, F, Fut>(
        &self,
        mut attempt: F,
        may_retry: &(dyn Fn() -> bool + Send + Sync),
    ) -> anyhow::Result<T>
    where
        F: FnMut() -> Fut + Send,
        Fut: Future<Output = anyhow::Result<T>> + Send,
    {
        let started = Instant::now();
        let control = WaitControl { wait: self };
        let outcome = crate::retry::run(&RetryPolicy::NETWORK_WAIT, &control, |_n| {
            let sent = SEND_STOP.scope(self.stopped.clone(), attempt());
            async move {
                let e = match sent.await {
                    Ok(v) => return Attempt::Done(v),
                    Err(e) => e,
                };
                // This wait keeps no attempt trail of its own: the transport's records are on
                // the error.
                let stop = |e| Attempt::Stop {
                    record: AttemptRecord::default(),
                    last: e,
                };
                match classify_error(&e) {
                    FailureClass::Transport => {}
                    FailureClass::AuthOrBilling => {
                        // Nothing a wait does fixes the key or the account.
                        self.stop();
                        return stop(e);
                    }
                    _ => return stop(e),
                }
                // Only a dropped connection waits: a stalled stream or a reply that timed out may
                // be billed, and an HTTP answer is the provider answering.
                if !crate::failure::is_dropped_connection(&e) {
                    return stop(e);
                }
                if self.is_stopped() || !may_retry() {
                    return stop(e);
                }
                Attempt::Retry {
                    failure: Failure {
                        reason: RetryReason::Network,
                        retry_after: None,
                        long_wait: true,
                    },
                    record: AttemptRecord::default(),
                    last: e,
                }
            }
        })
        .await;
        match outcome {
            Outcome::Done { value, .. } => Ok(value),
            Outcome::GaveUp {
                last,
                why: GiveUp::NetworkWaitSpent,
                waited,
                ..
            } => Err(last.context(NetworkWaitExhausted { waited, started })),
            Outcome::GaveUp { last, .. } | Outcome::Stopped { last, .. } => Err(last),
        }
    }
}

/// How the long wait waits and stops: on the process sleeper, woken at once by a stop, and each
/// step announced to the operator.
struct WaitControl<'a> {
    wait: &'a NetworkWait,
}

impl RetryControl for WaitControl<'_> {
    type Stop = ();

    fn sleep<'a>(&'a self, d: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            // Registered before the stop is checked, so a stop between the check and the sleep
            // still wakes it.
            let woken = self.wait.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            if self.wait.is_stopped() {
                return;
            }
            tokio::select! {
                () = ProcessSleeper.sleep(d) => {}
                () = woken => {}
            }
        })
    }

    fn stop(&self, _at: Moment) -> Option<()> {
        self.wait.is_stopped().then_some(())
    }

    fn random(&self) -> u64 {
        // The network wait has no jitter, so nothing draws this.
        0
    }

    fn on_wait(&self, _record: &AttemptRecord, _attempt: u32, delay: Duration, waited: Duration) {
        crate::print::errln!(
            "[camerata] the model provider could not be reached; waiting {} for the network \
             before sending the request again ({} of about {} minutes waited so far)",
            spoken_wait(delay),
            spoken_wait(waited),
            NETWORK_WAIT_TOTAL.as_secs() / 60
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::failure::LlmCallFailure;
    use std::sync::atomic::AtomicU64;
    use std::sync::{Arc, Mutex};

    /// A sleeper that records each wait and returns at once.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<Duration>>);

    impl Sleeper for Recorder {
        fn sleep<'a>(
            &'a self,
            d: Duration,
        ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
            self.0.lock().unwrap().push(d);
            Box::pin(async {})
        }
    }

    /// Serializes the tests here: the process sleeper is process-wide.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn transport() -> anyhow::Error {
        anyhow::Error::new(LlmCallFailure::new(
            FailureClass::Transport,
            "Anthropic API request failed: connection reset",
        ))
    }

    fn auth() -> anyhow::Error {
        anyhow::Error::new(LlmCallFailure::new(
            FailureClass::AuthOrBilling,
            "Anthropic API HTTP 401: invalid x-api-key",
        ))
    }

    async fn with_recorder<T>(f: impl Future<Output = T>) -> (T, Vec<Duration>) {
        let rec = Arc::new(Recorder::default());
        crate::retry::set_process_sleeper(Some(rec.clone()));
        let out = f.await;
        crate::retry::set_process_sleeper(None);
        let waits = rec.0.lock().unwrap().clone();
        (out, waits)
    }

    #[tokio::test]
    async fn a_short_drop_waits_and_sends_the_same_request_again() {
        let _g = SERIAL.lock().await;
        let wait = NetworkWait::new();
        let sends = AtomicU64::new(0);
        let (out, waits) = with_recorder(wait.run(
            || {
                let n = sends.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n < 2 {
                        Err(transport())
                    } else {
                        Ok("reply")
                    }
                }
            },
            &|| true,
        ))
        .await;
        assert_eq!(out.unwrap(), "reply");
        assert_eq!(sends.load(Ordering::SeqCst), 3);
        assert_eq!(waits, NETWORK_WAIT_STEPS[..2].to_vec());
    }

    /// The owner's schedule (binding answer, 2026-11-30): a dropped connection is sent again
    /// after 30 seconds, then after 1, 2, 4 and 8 minutes (about 15 minutes in all), and only
    /// then is the outage declared.
    #[test]
    fn the_wait_is_thirty_seconds_then_one_two_four_and_eight_minutes() {
        let secs: Vec<u64> = NETWORK_WAIT_STEPS.iter().map(Duration::as_secs).collect();
        assert_eq!(
            secs,
            vec![30, 60, 120, 240, 480],
            "the owner's backoff schedule"
        );
        assert_eq!(NETWORK_WAIT_TOTAL, Duration::from_secs(930));
    }

    /// The operator reads each step in plain words: the 30 second step is never "0 minutes".
    #[test]
    fn each_wait_step_is_spoken_in_seconds_or_minutes() {
        let spoken: Vec<String> = NETWORK_WAIT_STEPS.iter().map(|d| spoken_wait(*d)).collect();
        assert_eq!(
            spoken,
            vec![
                "30 seconds",
                "1 minute",
                "2 minutes",
                "4 minutes",
                "8 minutes"
            ]
        );
    }

    #[tokio::test]
    async fn a_long_drop_waits_fifteen_minutes_then_is_tagged_for_the_outage_stop() {
        let _g = SERIAL.lock().await;
        let wait = NetworkWait::new();
        let sends = AtomicU64::new(0);
        let (out, waits) = with_recorder(wait.run(
            || {
                sends.fetch_add(1, Ordering::SeqCst);
                async { Err::<(), _>(transport()) }
            },
            &|| true,
        ))
        .await;
        let e = out.unwrap_err();
        assert!(is_network_wait_exhausted(&e), "{e:#}");
        // The typed failure still reads through the tag: the class is unchanged.
        assert_eq!(classify_error(&e), FailureClass::Transport);
        assert_eq!(waits, NETWORK_WAIT_STEPS.to_vec());
        assert_eq!(waits.iter().sum::<Duration>(), NETWORK_WAIT_TOTAL);
        // The first send and one more after each of the five waits.
        assert_eq!(sends.load(Ordering::SeqCst), 6);
    }

    #[tokio::test]
    async fn an_exhausted_wait_is_tagged_with_when_the_call_started() {
        // This wait keeps no count of answers (a replay answers through it without the network):
        // every exhausted wait is tagged with its start, and the run's health record decides.
        let _g = SERIAL.lock().await;
        let wait = NetworkWait::new();
        let before = Instant::now();
        let (out, _) =
            with_recorder(wait.run(|| async { Err::<(), _>(transport()) }, &|| true)).await;
        let after = Instant::now();
        let e = out.unwrap_err();
        let tag = network_wait_exhausted_of(&e).expect("an exhausted wait is tagged");
        assert!(tag.started >= before && tag.started <= after, "{tag:?}");
        assert_eq!(tag.waited, NETWORK_WAIT_TOTAL);
    }

    #[tokio::test]
    async fn an_auth_failure_never_waits_and_stops_every_other_wait() {
        let _g = SERIAL.lock().await;
        let wait = NetworkWait::new();
        let (out, waits) =
            with_recorder(wait.run(|| async { Err::<(), _>(auth()) }, &|| true)).await;
        let e = out.unwrap_err();
        assert!(!is_network_wait_exhausted(&e));
        assert!(waits.is_empty(), "an auth failure waited: {waits:?}");
        assert!(wait.is_stopped());
        // A transport failure after the stop does not wait either.
        let (out, waits) =
            with_recorder(wait.run(|| async { Err::<(), _>(transport()) }, &|| true)).await;
        assert!(out.is_err());
        assert!(waits.is_empty(), "a stopped run waited: {waits:?}");
    }

    /// A sleeper that stops `wait` while the request sleeps.
    struct StopsWhileAsleep(Arc<NetworkWait>);

    impl Sleeper for StopsWhileAsleep {
        fn sleep<'a>(
            &'a self,
            _d: Duration,
        ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
            self.0.stop();
            Box::pin(async {})
        }
    }

    #[tokio::test]
    async fn a_stop_that_arrives_while_asleep_ends_the_wait_without_another_send() {
        let _g = SERIAL.lock().await;
        let wait = Arc::new(NetworkWait::new());
        crate::retry::set_process_sleeper(Some(Arc::new(StopsWhileAsleep(wait.clone()))));
        let sends = AtomicU64::new(0);
        let out = wait
            .run(
                || {
                    sends.fetch_add(1, Ordering::SeqCst);
                    async { Err::<(), _>(transport()) }
                },
                &|| true,
            )
            .await;
        crate::retry::set_process_sleeper(None);
        assert!(out.is_err());
        assert_eq!(
            sends.load(Ordering::SeqCst),
            1,
            "a stopped run sent the request again after its wait"
        );
    }

    #[tokio::test]
    async fn a_stop_during_a_wait_ends_it_without_another_send() {
        let _g = SERIAL.lock().await;
        let wait = Arc::new(NetworkWait::new());
        let sends = AtomicU64::new(0);
        let w = wait.clone();
        let (out, waits) = with_recorder(wait.run(
            || {
                sends.fetch_add(1, Ordering::SeqCst);
                // The operator stops the run while this request is down.
                w.stop();
                async { Err::<(), _>(transport()) }
            },
            &|| true,
        ))
        .await;
        assert!(out.is_err());
        assert_eq!(sends.load(Ordering::SeqCst), 1);
        assert!(waits.is_empty());
    }

    /// A sleeper for the transport's own quick retries that stops the run's wait as it sleeps:
    /// the operator's stop lands while a call is between two quick retries.
    struct StopWhileRetrying(Arc<NetworkWait>);

    impl Sleeper for StopWhileRetrying {
        fn sleep<'a>(
            &'a self,
            _d: Duration,
        ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
            self.0.stop();
            Box::pin(async {})
        }
    }

    /// The stop reaches the transport's own quick retries too (#583): a call that is between two
    /// of them when the run stops never sends again. The first network step (30 seconds) is as
    /// long as the last quick retry, so a stop can land in either wait.
    #[tokio::test]
    async fn a_stop_between_the_transports_quick_retries_ends_them_without_another_send() {
        let _g = SERIAL.lock().await;
        let wait = Arc::new(NetworkWait::new());
        let quick = StopWhileRetrying(wait.clone());
        let sends = AtomicU64::new(0);
        let (out, waits) = with_recorder(wait.run(
            || async {
                crate::retry::drive::<(), String, _, _>(&quick, |_attempt| {
                    sends.fetch_add(1, Ordering::SeqCst);
                    async {
                        crate::retry::Step::Retry {
                            reason: crate::retry::RetryReason::Network,
                            retry_after: None,
                            record: crate::failure::AttemptRecord::new("api", "claude-sonnet-5-5"),
                            last: "connection reset".to_string(),
                        }
                    }
                })
                .await
                .map(|(v, _)| v)
                .map_err(|_| transport())
            },
            &|| true,
        ))
        .await;
        assert!(out.is_err());
        assert_eq!(
            sends.load(Ordering::SeqCst),
            1,
            "a quick retry sent the request again after the stop"
        );
        assert!(waits.is_empty(), "a stopped run waited: {waits:?}");
    }

    /// A named case: what it stands for, and the error its every send fails with.
    type Case = (&'static str, fn() -> anyhow::Error);

    /// A transport failure whose last attempt is `last`.
    fn transport_after(last: crate::failure::AttemptRecord) -> anyhow::Error {
        let mut f = LlmCallFailure::new(FailureClass::Transport, "Anthropic API request failed");
        f.attempts = vec![last];
        anyhow::Error::new(f)
    }

    /// Sends and waits for a call that always fails with `make()`.
    async fn sends_and_waits(make: fn() -> anyhow::Error) -> (u64, Vec<Duration>) {
        let wait = NetworkWait::new();
        let sends = AtomicU64::new(0);
        let (out, waits) = with_recorder(wait.run(
            || {
                sends.fetch_add(1, Ordering::SeqCst);
                async move { Err::<(), _>(make()) }
            },
            &|| true,
        ))
        .await;
        assert!(out.is_err());
        (sends.load(Ordering::SeqCst), waits)
    }

    /// Only a dropped connection waits for the network: a stalled stream and
    /// a reply that timed out reached the provider and may be billed, and the transport already
    /// retried a stall once, so neither is sent again here; an HTTP answer (a 5xx) is the
    /// provider answering, not the network being gone.
    #[tokio::test]
    async fn a_stall_a_reply_timeout_and_an_http_answer_are_never_waited_out() {
        let _g = SERIAL.lock().await;
        let cases: [Case; 3] = [
            ("a stalled stream", || {
                transport_after(crate::failure::AttemptRecord {
                    stalled: true,
                    ..crate::failure::AttemptRecord::default()
                })
            }),
            ("a reply timeout", || {
                transport_after(crate::failure::AttemptRecord {
                    reply_timeout: true,
                    ..crate::failure::AttemptRecord::default()
                })
            }),
            ("an HTTP 503", || {
                transport_after(crate::failure::AttemptRecord {
                    http_status: Some(503),
                    ..crate::failure::AttemptRecord::default()
                })
            }),
        ];
        for (what, make) in cases {
            let (sends, waits) = sends_and_waits(make).await;
            assert_eq!(sends, 1, "{what} was sent again by the network wait");
            assert!(waits.is_empty(), "{what} waited for the network: {waits:?}");
        }
    }

    /// A refused connection and a dropped one still wait and send the same request again.
    #[tokio::test]
    async fn a_failed_connect_and_a_dropped_connection_still_wait() {
        let _g = SERIAL.lock().await;
        let cases: [Case; 3] = [
            ("a refused connection", || {
                transport_after(crate::failure::AttemptRecord {
                    not_sent: true,
                    ..crate::failure::AttemptRecord::default()
                })
            }),
            ("a dropped connection", || {
                transport_after(crate::failure::AttemptRecord::default())
            }),
            ("an untyped connection reset", transport),
        ];
        for (what, make) in cases {
            let (sends, waits) = sends_and_waits(make).await;
            assert_eq!(sends, 6, "{what}: the first send and one after each wait");
            assert_eq!(waits, NETWORK_WAIT_STEPS.to_vec(), "{what}");
        }
    }

    /// A sleeper whose every wait lasts for ever: the network step a call is asleep in.
    struct Forever;

    impl Sleeper for Forever {
        fn sleep<'a>(
            &'a self,
            _d: Duration,
        ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
            Box::pin(std::future::pending())
        }
    }

    /// A stop (or an auth failure elsewhere) wakes a call already asleep in a network step, so
    /// a stopped run never sits out the rest of an 8 minute step.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stop_wakes_a_call_already_asleep_in_a_network_step() {
        let _g = SERIAL.lock().await;
        crate::retry::set_process_sleeper(Some(Arc::new(Forever)));
        let wait = Arc::new(NetworkWait::new());
        let sends = Arc::new(AtomicU64::new(0));
        let call = {
            let (wait, sends) = (wait.clone(), sends.clone());
            tokio::spawn(async move {
                wait.run(
                    || {
                        sends.fetch_add(1, Ordering::SeqCst);
                        async { Err::<(), _>(transport()) }
                    },
                    &|| true,
                )
                .await
            })
        };
        // The call failed once and is now asleep in the first network step.
        while sends.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        wait.stop();
        let ended = tokio::time::timeout(Duration::from_secs(5), call).await;
        crate::retry::set_process_sleeper(None);
        assert!(
            ended.is_ok(),
            "the stop did not wake the call asleep in its network step"
        );
        assert_eq!(
            sends.load(Ordering::SeqCst),
            1,
            "nothing was sent after the stop"
        );
    }

    #[tokio::test]
    async fn a_content_failure_and_a_rate_limit_come_back_unchanged() {
        let _g = SERIAL.lock().await;
        for class in [FailureClass::Content, FailureClass::RateLimited] {
            let wait = NetworkWait::new();
            let (out, waits) = with_recorder(wait.run(
                || async move { Err::<(), _>(anyhow::Error::new(LlmCallFailure::new(class, "x"))) },
                &|| true,
            ))
            .await;
            assert!(out.is_err());
            assert!(waits.is_empty(), "{class:?} waited");
            assert!(!wait.is_stopped(), "{class:?} stopped the run");
        }
    }

    #[tokio::test]
    async fn a_request_that_may_not_retry_returns_at_once() {
        let _g = SERIAL.lock().await;
        let wait = NetworkWait::new();
        let (out, waits) =
            with_recorder(wait.run(|| async { Err::<(), _>(transport()) }, &|| false)).await;
        let e = out.unwrap_err();
        assert!(!is_network_wait_exhausted(&e));
        assert!(waits.is_empty());
    }
}
