//! The one retry policy type and the one retry loop for model calls (#284).
//!
//! Every place that sends a model request and tries again after a failure goes through
//! [`run`] with a [`RetryPolicy`]. The policy holds every wait table: the counted schedule
//! (2, 8 and 30 seconds), the longer schedule of an overloaded provider, the one retry of a
//! stalled stream, the long wait for the network (#582), the cap on a `retry-after`, the
//! per-call wait budget and the agent finder's wait-out of rate limits and overloads with its
//! jitter. There are three named policies, one per kind of caller:
//!
//! - [`RetryPolicy::ENGINE`]: the transport's quick retries (`complete_api`, the batch
//!   endpoints, the `claude` CLI backend), with no jitter and a one-minute wait budget.
//! - [`RetryPolicy::NETWORK_WAIT`]: the long wait above those quick retries
//!   ([`crate::network_wait::NetworkWait::run`]): only the network steps.
//! - [`RetryPolicy::AGENT_FINDER`]: the agent finder's API transport, which waits out a rate
//!   limit or an overload under a 30 minute deadline, jitters its waits so pieces in flight do
//!   not retry in step, and follows the counted schedule with the long network wait itself.
//!
//! The decision ([`RetryPolicy::next_wait`]) is a plain function of the failure and what the
//! call has waited so far. The loop ([`run`]) is the only code that sleeps between attempts, and
//! it sleeps in one place: [`RetryControl::sleep`]. That is the seam #286 injects the clock and
//! the sleeper through.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::failure::AttemptRecord;

/// The counted schedule, in seconds, one wait per retry.
const BACKOFF_SCHEDULE_SECS: [u64; 3] = [2, 8, 30];

/// The schedule for an overloaded provider (529, 503): it clears more slowly than a rate limit,
/// so the waits are longer and there is one more of them.
const OVERLOADED_SCHEDULE_SECS: [u64; 4] = [5, 20, 60, 120];

/// The one wait before the one retry of a stalled stream, in seconds.
const STREAM_STALL_SCHEDULE_SECS: [u64; 1] = [2];

/// The waits between sends of a request whose network is down, in order (#582). Their sum is
/// [`crate::network_wait::NETWORK_WAIT_TOTAL`].
pub const NETWORK_WAIT_STEPS: [Duration; 5] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(4 * 60),
    Duration::from_secs(8 * 60),
];

// The steps and the total are one schedule: a change to one without the other fails the build.
const _: () = {
    let mut sum = 0;
    let mut i = 0;
    while i < NETWORK_WAIT_STEPS.len() {
        sum += NETWORK_WAIT_STEPS[i].as_secs();
        i += 1;
    }
    assert!(sum == crate::network_wait::NETWORK_WAIT_TOTAL.as_secs());
};

/// The longest a `retry-after` is honoured. A provider asking for more than this is not going to
/// recover inside a run; the failure is recorded and the end-of-run second try picks it up.
pub const MAX_RETRY_AFTER: Duration = Duration::from_secs(300);

/// The most one engine call spends WAITING between attempts, summed over its retries, so a run
/// of calls against a down provider reaches the outage stop in about a minute. The schedule step
/// that would pass it is clipped to what remains (overloaded: 5, 20, 35), and once it is spent
/// the call fails with what it has. Only a 429 or a 529 that names a `retry-after` is exempt: the
/// stage runner paces those (RateLimited) under its own deadline.
pub const CALL_RETRY_WAIT_BUDGET: Duration = Duration::from_secs(60);

/// The agent finder's wait-out of a rate limit or an overload: the wait when the provider gave
/// no `retry-after` (before jitter), and the longest one call waits them out in all.
const FINDER_WAIT_OUT: WaitOut = WaitOut {
    step: Duration::from_secs(30),
    deadline: Duration::from_secs(30 * 60),
};

/// The agent finder's jitter: a wait without a `retry-after` is spread 30 percent either side; a
/// `retry-after` is spread upward by up to 20 percent (never shorter than asked).
const FINDER_JITTER: Jitter = Jitter {
    spread_percent: 30,
    retry_after_up_percent: 20,
};

/// The kind of failure being retried: an HTTP status, a transport-level error with no status
/// (network, connect, timeout), an overloaded answer reported without a status (a CLI's stderr,
/// an `overloaded_error` event), or a stalled stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryReason {
    HttpStatus(u16),
    Network,
    Overloaded,
    /// A streamed reply went silent for the idle window with nothing usable delivered. Retried
    /// ONCE: a stall that repeats is not a blip the schedule will clear, and each stalled
    /// attempt may already have been billed by the provider for the tokens it generated.
    StreamStall,
    /// A reply that arrived but cannot be read (a stream that does not fold into a message).
    /// Retried ONCE, on the stalled stream's schedule and for the same reasons.
    UnreadableReply,
}

impl RetryReason {
    /// True for the answers that get the longer schedule.
    pub(crate) fn is_overloaded(self) -> bool {
        matches!(
            self,
            Self::HttpStatus(529) | Self::HttpStatus(503) | Self::Overloaded
        )
    }

    /// True for a reply that began and is of no use: it stalled or cannot be read. The provider may
    /// have billed it, so it has a schedule and a count of its own.
    fn is_about_a_reply(self) -> bool {
        matches!(self, Self::StreamStall | Self::UnreadableReply)
    }

    /// True for a rate limit or an overload: what a policy with a [`WaitOut`] waits out.
    fn is_waited_out(self) -> bool {
        matches!(self, Self::HttpStatus(429)) || self.is_overloaded()
    }

    /// Whether a failure of this kind is ever retried (ignoring how many retries were made):
    /// 429, 529, any 5xx and a network error are; every other status (400, 401, 403, ...) is
    /// not, because waiting does not fix a bad request or a bad key.
    pub(crate) fn may_retry(self) -> bool {
        match self {
            Self::HttpStatus(status) => {
                status == 429 || status == 529 || (500..600).contains(&status)
            }
            Self::Network | Self::Overloaded | Self::StreamStall | Self::UnreadableReply => true,
        }
    }
}

/// How a policy waits out a rate limit or an overload instead of counting it against a schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitOut {
    /// The wait when the provider named no `retry-after` (before jitter).
    pub step: Duration,
    /// The longest one call waits in all (every wait it made, not only these); a wait that would
    /// pass it is not made and the call gives up ([`GiveUp::WaitOutDeadline`]).
    pub deadline: Duration,
}

/// How a policy spreads its waits so calls in flight do not retry in step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jitter {
    /// A wait without a `retry-after` is spread this many percent either side, uniformly.
    pub spread_percent: u64,
    /// A `retry-after` is spread upward by up to this many percent, never shortened.
    pub retry_after_up_percent: u64,
}

/// The one retry policy type. Each field is one table or limit; the named policies are the only
/// values production uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// The counted schedule, in seconds, for every retried failure that is not overloaded, a
    /// stalled stream or waited out.
    pub standard: &'static [u64],
    /// The counted schedule for an overloaded provider.
    pub overloaded: &'static [u64],
    /// The counted schedule for a stalled stream and for a reply that cannot be read.
    pub stream_stall: &'static [u64],
    /// The longest `retry-after` honoured.
    pub max_retry_after: Duration,
    /// The most a call waits between attempts in all, a `retry-after` on a 429 or a 529 aside.
    pub call_wait_budget: Option<Duration>,
    /// Waits out rate limits and overloads under a deadline instead of counting them.
    pub wait_out: Option<WaitOut>,
    /// Spreads the waits.
    pub jitter: Option<Jitter>,
    /// The long wait for the network, after the counted schedule, for a failure the caller
    /// marks [`Failure::long_wait`].
    pub network_steps: &'static [Duration],
}

impl RetryPolicy {
    /// The transport's quick retries: 2, 8 and 30 seconds (overloaded 5, 20, 60, 120; a stalled
    /// stream once after 2), a `retry-after` honoured up to five minutes, within a one-minute
    /// budget, no jitter.
    pub const ENGINE: Self = Self {
        standard: &BACKOFF_SCHEDULE_SECS,
        overloaded: &OVERLOADED_SCHEDULE_SECS,
        stream_stall: &STREAM_STALL_SCHEDULE_SECS,
        max_retry_after: MAX_RETRY_AFTER,
        call_wait_budget: Some(CALL_RETRY_WAIT_BUDGET),
        wait_out: None,
        jitter: None,
        network_steps: &[],
    };

    /// The long wait for the network above the quick retries (#582): only its steps.
    pub const NETWORK_WAIT: Self = Self {
        standard: &[],
        overloaded: &[],
        stream_stall: &[],
        max_retry_after: MAX_RETRY_AFTER,
        call_wait_budget: None,
        wait_out: None,
        jitter: None,
        network_steps: &NETWORK_WAIT_STEPS,
    };

    /// The agent finder's API transport: rate limits and overloads waited out under a 30 minute
    /// deadline, every other retried failure on the counted schedule, then the long network wait
    /// for a failure that marks it; every wait but a network step jittered; no budget.
    pub const AGENT_FINDER: Self = Self {
        standard: &BACKOFF_SCHEDULE_SECS,
        overloaded: &OVERLOADED_SCHEDULE_SECS,
        stream_stall: &STREAM_STALL_SCHEDULE_SECS,
        max_retry_after: MAX_RETRY_AFTER,
        call_wait_budget: None,
        wait_out: Some(FINDER_WAIT_OUT),
        jitter: Some(FINDER_JITTER),
        network_steps: &NETWORK_WAIT_STEPS,
    };

    /// The counted schedule for this kind of failure.
    pub(crate) fn schedule_for(&self, reason: RetryReason) -> &'static [u64] {
        if reason.is_about_a_reply() {
            self.stream_stall
        } else if reason.is_overloaded() {
            self.overloaded
        } else {
            self.standard
        }
    }

    /// The wait before the next attempt of a call in `state` that just failed with `failure`,
    /// or why the call gives up. Updates `state` with the wait it returns. `random` is drawn
    /// only by a policy with [`Jitter`].
    pub fn next_wait(
        &self,
        state: &mut RetryState,
        failure: &Failure,
        random: &mut dyn FnMut() -> u64,
    ) -> Result<Duration, GiveUp> {
        if !failure.reason.may_retry() {
            return Err(GiveUp::NotRetryable);
        }
        if let Some(wait_out) = self.wait_out.filter(|_| failure.reason.is_waited_out()) {
            let d = match failure.retry_after {
                Some(d) => self.spread_up(d.min(self.max_retry_after), random),
                None => self.jittered(wait_out.step, random),
            }
            .max(Duration::from_secs(1));
            if state.waited + d > wait_out.deadline {
                return Err(GiveUp::WaitOutDeadline);
            }
            state.waited += d;
            return Ok(d);
        }
        let schedule = self.schedule_for(failure.reason);
        let taken = state.taken(failure.reason);
        if let Some(&secs) = schedule.get(*taken as usize) {
            let mut d = match failure.retry_after {
                Some(d) => self.spread_up(d.min(self.max_retry_after), random),
                None => self.jittered(Duration::from_secs(secs), random),
            };
            if let Some(budget) = self.call_wait_budget {
                if !is_paced(failure.reason, failure.retry_after) {
                    // The step that would pass the budget is clipped to what remains; with
                    // nothing left the call fails with what it has.
                    let remaining = budget.saturating_sub(state.waited);
                    if remaining.is_zero() {
                        return Err(GiveUp::BudgetSpent);
                    }
                    d = d.min(remaining);
                }
            }
            *state.taken(failure.reason) += 1;
            state.waited += d;
            return Ok(d);
        }
        if failure.long_wait {
            let Some(&d) = self.network_steps.get(state.network_steps) else {
                return Err(GiveUp::NetworkWaitSpent);
            };
            state.network_steps += 1;
            state.waited += d;
            return Ok(d);
        }
        Err(GiveUp::ScheduleSpent)
    }

    /// `d` spread by the policy's jitter either side, uniformly; `d` itself with no jitter.
    fn jittered(&self, d: Duration, random: &mut dyn FnMut() -> u64) -> Duration {
        let Some(jitter) = self.jitter else { return d };
        // A point in 0..=2 * spread, then moved to -spread..=spread.
        let point = random() % (2 * jitter.spread_percent + 1);
        scaled(d, 100 + point - jitter.spread_percent)
    }

    /// A wait the provider asked for, spread upward by the policy's jitter, never shorter; `d`
    /// itself with no jitter.
    fn spread_up(&self, d: Duration, random: &mut dyn FnMut() -> u64) -> Duration {
        let Some(jitter) = self.jitter else { return d };
        scaled(d, 100 + random() % (jitter.retry_after_up_percent + 1))
    }
}

/// `d` scaled to `percent` of itself, to the millisecond.
fn scaled(d: Duration, percent: u64) -> Duration {
    Duration::from_millis(u64::try_from(d.as_millis()).unwrap_or(u64::MAX) / 100 * percent)
}

/// True for a wait the stage runner paces itself and holds under its own deadline: a 429 or a 529
/// that carries a `retry-after`. Every other wait (a 500 to 504 is class Transport and is not
/// paced, with or without a `retry-after`) counts against the call's wait budget.
fn is_paced(reason: RetryReason, retry_after: Option<Duration>) -> bool {
    retry_after.is_some()
        && matches!(
            reason,
            RetryReason::HttpStatus(429) | RetryReason::HttpStatus(529)
        )
}

/// What one call has waited so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetryState {
    /// Steps of the counted schedule taken (a waited-out failure takes none, and neither does a
    /// reply counted in `replies`).
    pub counted: u32,
    /// Repeats made because a reply stalled or could not be read. Counted apart from `counted`:
    /// lost connections before it must not use up the one repeat of a damaged reply, and a damaged
    /// reply must not use up a wait for the network.
    pub replies: u32,
    /// Steps of the long network wait taken.
    pub network_steps: usize,
    /// Every wait made, summed.
    pub waited: Duration,
}

impl RetryState {
    /// How many steps of `reason`'s schedule the call has taken.
    fn taken(&mut self, reason: RetryReason) -> &mut u32 {
        if reason.is_about_a_reply() {
            &mut self.replies
        } else {
            &mut self.counted
        }
    }
}

/// One failed attempt, as the policy reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    pub reason: RetryReason,
    /// What the provider asked to wait, if it said.
    pub retry_after: Option<Duration>,
    /// Whether the long wait for the network covers this failure once the counted schedule is
    /// spent. The caller decides: the engine's long wait covers a dropped connection only, the
    /// agent finder's covers every transport failure but a reply that timed out.
    pub long_wait: bool,
}

/// Why a call stopped retrying on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiveUp {
    /// The attempt said waiting cannot fix it, or its reason is never retried.
    NotRetryable,
    /// The counted schedule ran out.
    ScheduleSpent,
    /// The call's wait budget ran out.
    BudgetSpent,
    /// The next wait-out wait would pass the deadline.
    WaitOutDeadline,
    /// The counted schedule and the long network wait both ran out.
    NetworkWaitSpent,
}

/// What one attempt came to.
pub enum Attempt<T, E> {
    /// The call succeeded.
    Done(T),
    /// The call failed in a way that can clear: retried while the policy allows. `last` is what
    /// the caller gets back if it gives up.
    Retry {
        failure: Failure,
        record: AttemptRecord,
        last: E,
    },
    /// The call failed in a way waiting does not fix: stop at once.
    Stop { record: AttemptRecord, last: E },
}

/// What a call came to once the loop ended.
pub enum Outcome<T, E, S> {
    /// The call succeeded, after the failed attempts in `trail`.
    Done { value: T, trail: Vec<AttemptRecord> },
    /// The call gave up: its last failure, why, and how long it waited between attempts in all.
    GaveUp {
        last: E,
        trail: Vec<AttemptRecord>,
        why: GiveUp,
        waited: Duration,
    },
    /// The caller's stop ended the call before or after a wait ([`RetryControl::stop`]).
    Stopped {
        last: E,
        trail: Vec<AttemptRecord>,
        stop: S,
    },
}

/// When the loop asks [`RetryControl::stop`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The wait is decided and recorded and has not started.
    BeforeWait,
    /// The wait ended (or was woken).
    AfterWait,
}

/// What a caller of [`run`] supplies besides the attempt: how to wait, when to stop and where
/// the jitter's randomness comes from.
pub trait RetryControl: Send + Sync {
    /// What a stop carries back to the caller.
    type Stop;

    /// Wait `d` before the next attempt. THE one place a retry sleeps (#286 injects the clock
    /// and the sleeper here).
    fn sleep<'a>(&'a self, d: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

    /// A stop that ends the call without another attempt, if one was raised. Asked before every
    /// wait and after it.
    fn stop(&self, at: Moment) -> Option<Self::Stop>;

    /// A random number, drawn only by a policy with [`Jitter`].
    fn random(&self) -> u64;

    /// Told of every wait before it starts: the record of the attempt that failed (its
    /// `wait_secs` set), its zero-based number, the wait, and what the call waited before it.
    fn on_wait(&self, record: &AttemptRecord, attempt: u32, delay: Duration, waited: Duration) {
        let _ = (record, attempt, delay, waited);
    }
}

/// THE retry loop for model calls. Runs `attempt_fn(n)` for n = 0, 1, ... until it succeeds,
/// reports a failure that waiting cannot fix, the policy gives up or the control stops it. Every
/// retried attempt's record gets the `retry-after` the provider sent and the wait before the next
/// attempt; the trail of failed attempts comes back with the outcome.
pub async fn run<T, E, C, F, Fut>(
    policy: &RetryPolicy,
    control: &C,
    mut attempt_fn: F,
) -> Outcome<T, E, C::Stop>
where
    C: RetryControl + ?Sized,
    F: FnMut(u32) -> Fut,
    Fut: Future<Output = Attempt<T, E>>,
{
    let mut trail: Vec<AttemptRecord> = Vec::new();
    let mut state = RetryState::default();
    let mut attempt: u32 = 0;
    loop {
        let (failure, mut record, last) = match attempt_fn(attempt).await {
            Attempt::Done(value) => return Outcome::Done { value, trail },
            Attempt::Stop { record, last } => {
                trail.push(record);
                return Outcome::GaveUp {
                    last,
                    trail,
                    why: GiveUp::NotRetryable,
                    waited: state.waited,
                };
            }
            Attempt::Retry {
                failure,
                record,
                last,
            } => (failure, record, last),
        };
        record.retry_after_secs = failure.retry_after.map(|d| d.as_secs());
        let waited = state.waited;
        let delay = match policy.next_wait(&mut state, &failure, &mut || control.random()) {
            Ok(delay) => delay,
            Err(why) => {
                trail.push(record);
                return Outcome::GaveUp {
                    last,
                    trail,
                    why,
                    waited: state.waited,
                };
            }
        };
        record.wait_secs = Some(delay.as_secs());
        control.on_wait(&record, attempt, delay, waited);
        trail.push(record);
        if let Some(stop) = control.stop(Moment::BeforeWait) {
            return Outcome::Stopped { last, trail, stop };
        }
        control.sleep(delay).await;
        if let Some(stop) = control.stop(Moment::AfterWait) {
            return Outcome::Stopped { last, trail, stop };
        }
        attempt += 1;
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
