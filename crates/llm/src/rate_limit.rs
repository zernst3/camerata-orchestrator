//! Per-provider RPM rate limiter.
//!
//! Bursty model work routed through a rate-limited provider (OpenRouter free tier = ~20
//! req/min) would otherwise generate 429s. This module provides a shared, cloneable
//! [`ProviderRateLimiter`] that self-throttles: callers `await`
//! [`ProviderRateLimiter::acquire`] before sending an HTTP request, and the future
//! resolves only when a slot is free.
//!
//! # Design
//!
//! One token-bucket per provider string. Each bucket is a [`tokio::sync::Semaphore`]
//! pre-loaded with `capacity` tokens (= the per-minute cap). Every `acquire` consumes
//! one token via `sem.acquire().forget()`. A background refill task — spawned on the
//! first `acquire` call (so construction is safe outside a tokio runtime) — adds one
//! token back every `60s / cap` seconds, keeping throughput at or below the cap.
//!
//! Unlimited providers (not listed in the RPM map) skip the semaphore entirely and
//! return immediately from `acquire`.
//!
//! # Default RPM config
//!
//!   - `"openrouter"` → 20 RPM
//!   - all other providers → unlimited (immediate return)
//!
//! Extend by passing a custom `[(provider, rpm)]` slice to
//! [`ProviderRateLimiter::with_limits`].

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::Semaphore;

/// Default per-provider request-per-minute caps. Providers absent from this list are
/// unlimited.
pub const DEFAULT_RPM: &[(&str, u32)] = &[("openrouter", 20)];

/// Internal state for one provider's token bucket.
struct Bucket {
    sem: Arc<Semaphore>,
    capacity: u32,
    /// Interval between refill ticks (`60s / capacity`).
    interval: Duration,
    /// Ensures the background refill task is only spawned once, on the first `acquire`.
    spawned: OnceLock<()>,
}

impl Bucket {
    fn new(capacity: u32) -> Self {
        let interval = Duration::from_secs(60) / capacity;
        Self {
            sem: Arc::new(Semaphore::new(capacity as usize)),
            capacity,
            interval,
            spawned: OnceLock::new(),
        }
    }

    /// Ensure the background refill task is running. Safe to call repeatedly; spawns
    /// exactly once (guarded by `OnceLock`). Must be called from within a tokio runtime
    /// (i.e. from an async context), which is always the case since `acquire` is async.
    fn ensure_refill_spawned(&self) {
        self.spawned.get_or_init(|| {
            let sem = self.sem.clone();
            let interval = self.interval;
            let capacity = self.capacity;
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(interval).await;
                    // Only add if below the cap so the bucket never overflows.
                    if sem.available_permits() < capacity as usize {
                        sem.add_permits(1);
                    }
                }
            });
        });
    }

    async fn acquire(&self) {
        self.ensure_refill_spawned();
        // Consume one token. `forget()` means the permit is NOT returned on drop —
        // the refill task, not `Drop`, controls when the token comes back. This
        // implements the token-bucket semantics (fixed-rate refill) rather than the
        // leaky-bucket semantics (token returns immediately when the call finishes).
        let permit = self
            .sem
            .acquire()
            .await
            .expect("rate-limit semaphore closed unexpectedly");
        permit.forget();
    }
}

/// A shared, cheaply-cloneable per-provider rate limiter.
///
/// Clone it freely — all clones share the same underlying buckets.
///
/// Construction is safe outside a tokio runtime (no tasks are spawned until the first
/// `acquire` call).
#[derive(Clone, Debug)]
pub struct ProviderRateLimiter {
    /// Keyed by lowercase provider string. Providers absent from this map are unlimited.
    buckets: Arc<HashMap<String, Arc<Bucket>>>,
}

impl std::fmt::Debug for Bucket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bucket")
            .field("capacity", &self.capacity)
            .field("interval", &self.interval)
            .field("available", &self.sem.available_permits())
            .finish()
    }
}

impl ProviderRateLimiter {
    /// Build a limiter from the [`DEFAULT_RPM`] table (20 RPM for "openrouter",
    /// unlimited for all other providers).
    pub fn new() -> Self {
        Self::with_limits(DEFAULT_RPM)
    }

    /// Build a limiter from a custom `[(provider, rpm)]` slice. `rpm = 0` is treated
    /// as unlimited (no entry in the bucket map). Provider names are normalised to
    /// lowercase.
    pub fn with_limits(limits: &[(&str, u32)]) -> Self {
        let mut buckets: HashMap<String, Arc<Bucket>> = HashMap::new();
        for &(provider, rpm) in limits {
            if rpm == 0 {
                continue; // 0 = unlimited — omit from map
            }
            buckets.insert(provider.to_ascii_lowercase(), Arc::new(Bucket::new(rpm)));
        }
        Self {
            buckets: Arc::new(buckets),
        }
    }

    /// Acquire one slot for `provider`. Returns immediately when the provider is
    /// unlimited (no entry in the RPM map). When the provider is rate-limited, suspends
    /// the calling task until a refill token is available.
    ///
    /// The background refill task for the provider's bucket is lazily spawned on the
    /// first call, so this method must be called from a tokio async context (it always
    /// is in practice — callers are HTTP handlers or completer impls).
    pub async fn acquire(&self, provider: &str) {
        let key = provider.to_ascii_lowercase();
        if let Some(bucket) = self.buckets.get(&key) {
            bucket.acquire().await;
        }
        // No entry → unlimited → return immediately.
    }
}

impl Default for ProviderRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `fut` completes on its first poll. The clock is paused, so a zero-length deadline
    /// never lets time pass: a future that has to wait for a token or a timer is not ready, and
    /// no wall time is measured.
    async fn ready_now<F: std::future::Future>(fut: F) -> bool {
        tokio::time::timeout(Duration::ZERO, fut).await.is_ok()
    }

    // ── unlimited provider ────────────────────────────────────────────────────────

    /// An unlisted provider must return immediately (no blocking, no panic).
    #[tokio::test(start_paused = true)]
    async fn unlimited_provider_returns_immediately() {
        let limiter = ProviderRateLimiter::new();
        for provider in ["anthropic", "claude", "unknown-provider"] {
            assert!(
                ready_now(limiter.acquire(provider)).await,
                "{provider}: an unlimited provider must not block"
            );
        }
    }

    // ── keying / case-insensitivity ───────────────────────────────────────────────

    /// Provider keys are normalised to lowercase, so "OpenRouter" and "openrouter" hit
    /// the same bucket.
    #[tokio::test(start_paused = true)]
    async fn provider_keying_is_case_insensitive() {
        // 2-RPM bucket: two calls under two spellings drain it, so a third call of any
        // spelling must park. A lookup that missed the bucket would never park.
        let limiter = ProviderRateLimiter::with_limits(&[("openrouter", 2)]);
        assert!(
            ready_now(limiter.acquire("OpenRouter")).await,
            "the first call is within the cap"
        );
        assert!(
            ready_now(limiter.acquire("OPENROUTER")).await,
            "the second call, another spelling, is within the same cap"
        );
        assert!(
            !ready_now(limiter.acquire("openrouter")).await,
            "the third call must park: both spellings drained the same bucket"
        );
    }

    // ── cap enforcement + wait behaviour ─────────────────────────────────────────

    /// A rate-limited provider with cap=2 admits the first 2 requests at once. The 3rd parks
    /// until the first refill token, 30 s later (60 s / 2). The clock is paused, so the test
    /// decides when time passes: nothing is released before the refill, and it is released at it.
    #[tokio::test(start_paused = true)]
    async fn rate_limited_provider_parks_after_cap_exhausted() {
        let limiter = ProviderRateLimiter::with_limits(&[("testprovider", 2)]);
        assert!(
            ready_now(limiter.acquire("testprovider")).await,
            "the first call is within the cap"
        );
        assert!(
            ready_now(limiter.acquire("testprovider")).await,
            "the second call is within the cap"
        );

        let started = tokio::time::Instant::now();
        let limiter2 = limiter.clone();
        let third = tokio::spawn(async move {
            limiter2.acquire("testprovider").await;
            tokio::time::Instant::now()
        });
        // 29 s in, no refill has come yet: the third call is still parked.
        tokio::time::sleep(Duration::from_secs(29)).await;
        assert!(
            !third.is_finished(),
            "the third call must park while the bucket is empty"
        );
        // A watchdog on the paused clock: a call that is never released fails here, not by hanging.
        let released = tokio::time::timeout(Duration::from_secs(60), third)
            .await
            .expect("the third call is released by a refill within a minute")
            .expect("the task did not panic");
        assert!(
            released.duration_since(started) >= Duration::from_secs(30),
            "released after {:?}, before the first refill token",
            released.duration_since(started)
        );
    }

    // ── with_limits: rpm=0 treated as unlimited ───────────────────────────────────

    /// `rpm = 0` in a custom limit map is treated as unlimited (no bucket entry).
    #[tokio::test(start_paused = true)]
    async fn zero_rpm_is_unlimited() {
        let limiter = ProviderRateLimiter::with_limits(&[("myprovider", 0)]);
        for _ in 0..5 {
            assert!(
                ready_now(limiter.acquire("myprovider")).await,
                "rpm=0 must be treated as unlimited"
            );
        }
    }

    // ── construction outside a tokio runtime ─────────────────────────────────────

    /// `ProviderRateLimiter::new()` must not panic when called from a sync context (no
    /// tokio runtime active). Background tasks are only spawned on the first `acquire`.
    #[test]
    fn construction_is_safe_outside_tokio_runtime() {
        // This test runs in a plain sync thread (no #[tokio::test]), so there is no
        // runtime. Construction must succeed without panicking.
        let _limiter = ProviderRateLimiter::new();
        let _limiter2 = ProviderRateLimiter::with_limits(&[("openrouter", 5)]);
    }
}
