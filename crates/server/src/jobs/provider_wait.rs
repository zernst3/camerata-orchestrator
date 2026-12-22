//! A wait the provider asked for, kept on the job so the live view can say so (#948).
//!
//! A rate limit or an overload can hold a stage for minutes (`retry-after` up to five). The job
//! counts such a wait as activity, so it never reads as a stall; this is the other half: the job
//! poll serves the wait with its reason and how long until the retry goes out, and the live view
//! shows "Waiting on the provider's rate limit, retrying in 3m" in place of the stall warning.
//!
//! Several waits can run at once (the finder's pieces run in parallel), so each one holds its own
//! mark, taken by [`JobStore::provider_wait_started`] and dropped by its [`ProviderWaitGuard`]
//! when the wait ends or is cancelled. The poll shows the one whose retry comes first. The end of
//! a wait is measured on the async runtime's clock (`tokio::time::Instant`), which never jumps
//! with the wall clock and which a test can pause.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tokio::time::Instant;

use super::JobStore;

/// Why the provider asked the job to wait.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderWaitReason {
    /// A rate limit: HTTP 429 or an error named `rate_limit_error`.
    RateLimit,
    /// An overload: HTTP 529 or 503, or an error named `overloaded_error`.
    Overload,
}

/// The wait the job poll serves: why, and when the retry goes out.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ProviderWait {
    pub reason: ProviderWaitReason,
    /// Milliseconds until the retry goes out, at the time of the poll (zero once it is due).
    pub retry_in_ms: u128,
    /// The epoch-ms at which the retry goes out: the poll's own time plus `retry_in_ms`.
    pub until_ms: u128,
}

/// One running wait: when it ends and why.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mark {
    until: Instant,
    reason: ProviderWaitReason,
}

/// The job's running waits, by the token each one was given.
pub(super) type Marks = BTreeMap<u64, Mark>;

/// Tokens for waits, unique across every job of the process.
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

/// Ends one wait's mark when dropped: when the wait ends, or when it is cancelled mid-way (a
/// stopped run drops the future holding it), so a mark never outlives its wait.
#[must_use = "the wait reads as over as soon as the guard is dropped"]
pub struct ProviderWaitGuard {
    jobs: JobStore,
    id: String,
    token: u64,
}

impl Drop for ProviderWaitGuard {
    fn drop(&mut self) {
        self.jobs.with_meta(&self.id, |meta| {
            meta.provider_waits.remove(&self.token);
        });
    }
}

impl JobStore {
    /// The job is waiting on the provider until `until`, for `reason`. The wait shows in the job
    /// poll until the returned guard is dropped. For an unknown job the guard does nothing.
    pub fn provider_wait_started(
        &self,
        id: &str,
        until: Instant,
        reason: ProviderWaitReason,
    ) -> ProviderWaitGuard {
        let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
        self.with_meta(id, |meta| {
            meta.provider_waits.insert(token, Mark { until, reason });
        });
        ProviderWaitGuard {
            jobs: self.clone(),
            id: id.to_string(),
            token,
        }
    }

    /// The wait the job poll serves: of the job's running waits, the one whose retry comes
    /// first, measured from `now` (the runtime's clock) and `now_ms` (the poll's wall clock).
    /// `None` when the job is not waiting on the provider, or is unknown.
    pub fn provider_wait(&self, id: &str, now: Instant, now_ms: u128) -> Option<ProviderWait> {
        let mut first = None;
        self.with_meta(id, |meta| {
            first = meta
                .provider_waits
                .values()
                .min_by_key(|m| m.until)
                .copied();
        });
        first.map(|mark| {
            let retry_in_ms = mark.until.saturating_duration_since(now).as_millis();
            ProviderWait {
                reason: mark.reason,
                retry_in_ms,
                until_ms: now_ms.saturating_add(retry_in_ms),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_wait_shows_its_time_left_and_goes_when_its_guard_drops() {
        let jobs = JobStore::new();
        let id = jobs.create("scan", None);
        assert_eq!(jobs.provider_wait(&id, Instant::now(), 0), None);

        let guard = jobs.provider_wait_started(
            &id,
            Instant::now() + Duration::from_secs(300),
            ProviderWaitReason::RateLimit,
        );
        tokio::time::advance(Duration::from_secs(100)).await;
        let shown = jobs
            .provider_wait(&id, Instant::now(), 1_000_000)
            .expect("the wait shows");
        assert_eq!(shown.reason, ProviderWaitReason::RateLimit);
        assert_eq!(shown.retry_in_ms, 200_000);
        assert_eq!(shown.until_ms, 1_200_000);

        drop(guard);
        assert_eq!(jobs.provider_wait(&id, Instant::now(), 0), None);
    }

    #[tokio::test(start_paused = true)]
    async fn of_two_waits_the_first_retry_shows_and_the_other_stays_when_it_ends() {
        let jobs = JobStore::new();
        let id = jobs.create("scan", None);
        let now = Instant::now();
        let long = jobs.provider_wait_started(
            &id,
            now + Duration::from_secs(240),
            ProviderWaitReason::Overload,
        );
        let short = jobs.provider_wait_started(
            &id,
            now + Duration::from_secs(60),
            ProviderWaitReason::RateLimit,
        );
        let shown = jobs.provider_wait(&id, now, 0).expect("a wait shows");
        assert_eq!(
            (shown.reason, shown.retry_in_ms),
            (ProviderWaitReason::RateLimit, 60_000)
        );

        drop(short);
        let shown = jobs
            .provider_wait(&id, now, 0)
            .expect("the other wait shows");
        assert_eq!(
            (shown.reason, shown.retry_in_ms),
            (ProviderWaitReason::Overload, 240_000)
        );
        drop(long);
        assert_eq!(jobs.provider_wait(&id, now, 0), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_past_its_end_reads_as_due_now() {
        let jobs = JobStore::new();
        let id = jobs.create("scan", None);
        let _guard = jobs.provider_wait_started(
            &id,
            Instant::now() + Duration::from_secs(5),
            ProviderWaitReason::RateLimit,
        );
        tokio::time::advance(Duration::from_secs(9)).await;
        let shown = jobs.provider_wait(&id, Instant::now(), 42).expect("shown");
        assert_eq!((shown.retry_in_ms, shown.until_ms), (0, 42));
    }

    #[test]
    fn an_unknown_job_has_no_wait_and_its_guard_does_nothing() {
        let jobs = JobStore::new();
        let guard =
            jobs.provider_wait_started("job-none", Instant::now(), ProviderWaitReason::RateLimit);
        assert_eq!(jobs.provider_wait("job-none", Instant::now(), 0), None);
        drop(guard);
    }
}
