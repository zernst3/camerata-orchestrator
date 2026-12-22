//! Waiting on a condition, with a deadline and a failure that names what it waited for (#1105,
//! #775). Every wait in the browser harnesses goes through here, so no wait is a fixed sleep that
//! hopes something is done and none can run for ever: it polls the condition, returns the moment
//! the condition holds, and when the deadline passes it fails with "timed out after <deadline>
//! waiting for <what>". The condition is checked once more at the deadline, so a machine that
//! was slow to answer the last poll does not fail a wait whose condition had just come true.

use std::fmt;
use std::time::{Duration, Instant};

/// A wait whose deadline passed with its condition still false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TimedOut {
    /// What was waited for, in words that read after "waiting for".
    pub(crate) what: String,
    /// The deadline that passed.
    pub(crate) limit: Duration,
}

impl fmt::Display for TimedOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "timed out after {:?} waiting for {}",
            self.limit, self.what
        )
    }
}

impl std::error::Error for TimedOut {}

/// Poll `done` every `poll` until it is true. Returns how long the wait took, or [`TimedOut`]
/// naming `what` once `limit` has passed.
pub(crate) fn wait_on(
    what: &str,
    limit: Duration,
    poll: Duration,
    mut done: impl FnMut() -> bool,
) -> Result<Duration, TimedOut> {
    let start = Instant::now();
    loop {
        if done() {
            return Ok(start.elapsed());
        }
        if start.elapsed() >= limit {
            // One last look: the poll that ran past the deadline may have been the slow one.
            if done() {
                return Ok(start.elapsed());
            }
            return Err(TimedOut {
                what: what.to_string(),
                limit,
            });
        }
        std::thread::sleep(poll.min(limit.saturating_sub(start.elapsed())));
    }
}
