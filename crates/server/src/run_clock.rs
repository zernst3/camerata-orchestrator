//! The clock a run reads its start from (#780).
//!
//! A run's inspection date is the instant the run started, saved with the run
//! ([`crate::run_store::RunRecord::inspection_started_at`]) and printed by every surface of the
//! package. This module is the one place that instant is read from a clock, so a test can fix it
//! and a run that crosses midnight UTC is tested by construction, never by luck.
//!
//! The clock is the system clock unless a test fixes it with [`TEST_CLOCK_ENV`]. The fixed clock
//! is honoured only in this crate's own unit tests and in a process that also has
//! [`crate::pinned_tools::OFFLINE_ENV`] set, which every test that starts the `camerata` binary
//! sets (`camerata_test_env::offline_command`). A value that is set but cannot be read refuses the
//! run ([`check`]) rather than falling back to the system clock.

use chrono::{DateTime, Utc};

/// The environment variable a test sets to fix the run clock: an RFC 3339 instant, for example
/// `2026-12-04T23:59:30Z`. Read only in this crate's unit tests or when
/// [`crate::pinned_tools::OFFLINE_ENV`] is set as well.
pub const TEST_CLOCK_ENV: &str = "CAMERATA_TEST_CLOCK";

/// Why the fixed test clock could not be read. Its `Display` is the plain sentence the operator
/// sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableTestClock(pub String);

impl std::fmt::Display for UnreadableTestClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{TEST_CLOCK_ENV} is set to {:?}, which is not an RFC 3339 instant (for example \
             2026-12-04T23:59:30Z), so the run has no start time to record. Fix or unset it.",
            self.0
        )
    }
}

impl std::error::Error for UnreadableTestClock {}

/// Whether this process honours a fixed test clock: this crate's own unit tests, and a process
/// that is offline (the `camerata` binary as the tests start it).
fn honoured() -> bool {
    cfg!(test) || crate::pinned_tools::offline_requested()
}

/// The fixed test clock: `None` when no test fixed it (or the process does not honour it), the
/// instant when it did, the refusal when it is set but unreadable.
fn fixed() -> Result<Option<DateTime<Utc>>, UnreadableTestClock> {
    read_fixed(honoured(), std::env::var_os(TEST_CLOCK_ENV))
}

/// [`fixed`] over its inputs, so the rule is tested without the process it runs in.
fn read_fixed(
    honoured: bool,
    raw: Option<std::ffi::OsString>,
) -> Result<Option<DateTime<Utc>>, UnreadableTestClock> {
    if !honoured {
        return Ok(None);
    }
    let Some(raw) = raw else {
        return Ok(None);
    };
    let raw = raw.to_string_lossy().into_owned();
    if raw.trim().is_empty() {
        return Ok(None);
    }
    DateTime::parse_from_rfc3339(raw.trim())
        .map(|t| Some(t.with_timezone(&Utc)))
        .map_err(|_| UnreadableTestClock(raw))
}

/// Refuses a fixed test clock that is set but cannot be read. Called where a run is created
/// ([`crate::run_store::RunStore::create`]), before anything is saved, so no run starts with a
/// start time the operator did not intend.
pub fn check() -> Result<(), UnreadableTestClock> {
    fixed().map(|_| ())
}

/// Now, as the run reads it: the fixed test clock when a test set one, else the system clock.
/// A set but unreadable test clock is refused by [`check`] where the run starts; past that point
/// this reads the system clock for it.
pub fn now() -> DateTime<Utc> {
    fixed().ok().flatten().unwrap_or_else(Utc::now)
}

/// [`now`] as the run record and the report's provenance store it: RFC 3339, UTC, whole seconds.
pub fn now_rfc3339() -> String {
    now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

#[cfg(test)]
#[path = "run_clock_tests.rs"]
mod tests;
