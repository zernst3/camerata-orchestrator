//! Tests at the boundary of the one retry policy and loop (#284). The decisions are checked as
//! plain functions; the loop runs on tokio's paused clock with the real sleep, so a test proves
//! the waits were actually slept (the clock moved by their sum) without waiting for them.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use super::*;

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

fn failure(reason: RetryReason) -> Failure {
    Failure {
        reason,
        retry_after: None,
        long_wait: false,
    }
}

/// Every wait `policy` makes for `failures` in turn, with the random draw fixed at `draw`, and
/// how it gave up if it did.
fn waits(policy: &RetryPolicy, failures: &[Failure], draw: u64) -> (Vec<Duration>, Option<GiveUp>) {
    let mut state = RetryState::default();
    let mut out = Vec::new();
    for f in failures {
        match policy.next_wait(&mut state, f, &mut || draw) {
            Ok(d) => out.push(d),
            Err(why) => return (out, Some(why)),
        }
    }
    (out, None)
}

// ─── the engine ──────────────────────────────────────────────────────────────────────────────

#[test]
fn the_engine_waits_2_8_30_then_gives_up() {
    let f = failure(RetryReason::Network);
    let (w, why) = waits(&RetryPolicy::ENGINE, &[f; 4], 0);
    // 2 + 8 + 30 = 40, inside the one-minute budget.
    assert_eq!(w, vec![secs(2), secs(8), secs(30)]);
    assert_eq!(why, Some(GiveUp::ScheduleSpent));
}

#[test]
fn the_engine_clips_an_overload_to_its_one_minute_budget_then_gives_up() {
    let f = failure(RetryReason::HttpStatus(529));
    let (w, why) = waits(&RetryPolicy::ENGINE, &[f; 5], 0);
    assert_eq!(w, vec![secs(5), secs(20), secs(35)]);
    assert_eq!(why, Some(GiveUp::BudgetSpent));
}

#[test]
fn the_engine_exempts_a_paced_429_from_its_budget_and_caps_the_retry_after() {
    let f = Failure {
        retry_after: Some(secs(900)),
        ..failure(RetryReason::HttpStatus(429))
    };
    let (w, why) = waits(&RetryPolicy::ENGINE, &[f; 4], 0);
    assert_eq!(w, vec![secs(300); 3]);
    assert_eq!(why, Some(GiveUp::ScheduleSpent));
}

#[test]
fn the_engine_retries_a_stalled_stream_once() {
    let f = failure(RetryReason::StreamStall);
    let (w, why) = waits(&RetryPolicy::ENGINE, &[f; 2], 0);
    assert_eq!(w, vec![secs(2)]);
    assert_eq!(why, Some(GiveUp::ScheduleSpent));
}

#[test]
fn a_reply_that_cannot_be_read_is_asked_for_once_more() {
    let f = failure(RetryReason::UnreadableReply);
    for policy in [RetryPolicy::ENGINE, RetryPolicy::AGENT_FINDER] {
        let (w, why) = waits(&policy, &[f; 2], 0);
        assert_eq!(w.len(), 1);
        assert_eq!(why, Some(GiveUp::ScheduleSpent));
    }
}

/// Lost connections are counted on their own: whatever came before it, a damaged reply is asked for
/// once more, and it takes no wait away from the network.
#[test]
fn lost_connections_and_damaged_replies_do_not_use_up_each_others_repeats() {
    let lost = failure(RetryReason::Network);
    for of_a_reply in [RetryReason::UnreadableReply, RetryReason::StreamStall] {
        let damaged = failure(of_a_reply);
        for policy in [RetryPolicy::ENGINE, RetryPolicy::AGENT_FINDER] {
            let (w, why) = waits(&policy, &[lost, lost, damaged, lost, damaged], 0);
            assert_eq!(w.len(), 4, "{of_a_reply:?}: {w:?}");
            assert_eq!(why, Some(GiveUp::ScheduleSpent));
            // Three waits for the network, as without the damaged reply.
            let (w, _) = waits(&policy, &[damaged, lost, lost, lost, lost], 0);
            assert_eq!(w.len(), 4, "{of_a_reply:?}: {w:?}");
        }
    }
}

#[test]
fn no_policy_retries_a_status_waiting_cannot_fix() {
    for policy in [
        RetryPolicy::ENGINE,
        RetryPolicy::NETWORK_WAIT,
        RetryPolicy::AGENT_FINDER,
    ] {
        for status in [400, 401, 403, 404, 422] {
            let (w, why) = waits(&policy, &[failure(RetryReason::HttpStatus(status))], 0);
            assert!(w.is_empty());
            assert_eq!(why, Some(GiveUp::NotRetryable), "{status}");
        }
    }
}

#[test]
fn the_engine_never_jitters_and_never_waits_for_the_network() {
    let f = Failure {
        long_wait: true,
        ..failure(RetryReason::Network)
    };
    // A draw that would move a jittered wait does nothing here.
    let (w, why) = waits(&RetryPolicy::ENGINE, &[f; 4], 59);
    assert_eq!(w, vec![secs(2), secs(8), secs(30)]);
    assert_eq!(
        why,
        Some(GiveUp::NetworkWaitSpent),
        "no network steps to take"
    );
}

// ─── the long network wait ──────────────────────────────────────────────────────────────────

#[test]
fn the_network_wait_takes_its_five_steps_then_is_spent() {
    let f = Failure {
        long_wait: true,
        ..failure(RetryReason::Network)
    };
    let (w, why) = waits(&RetryPolicy::NETWORK_WAIT, &[f; 6], 0);
    assert_eq!(w, NETWORK_WAIT_STEPS.to_vec());
    assert_eq!(why, Some(GiveUp::NetworkWaitSpent));
}

// ─── the agent finder ───────────────────────────────────────────────────────────────────────

#[test]
fn the_finder_jitters_its_counted_schedule_across_the_whole_band() {
    let f = failure(RetryReason::HttpStatus(500));
    // The draw is a point in 0..=60 percent, moved to -30..=30.
    let (low, _) = waits(&RetryPolicy::AGENT_FINDER, &[f; 3], 0);
    let (mid, _) = waits(&RetryPolicy::AGENT_FINDER, &[f; 3], 30);
    let (high, _) = waits(&RetryPolicy::AGENT_FINDER, &[f; 3], 60);
    assert_eq!(
        low,
        vec![
            Duration::from_millis(1_400),
            Duration::from_millis(5_600),
            secs(21)
        ]
    );
    assert_eq!(mid, vec![secs(2), secs(8), secs(30)]);
    assert_eq!(
        high,
        vec![
            Duration::from_millis(2_600),
            Duration::from_millis(10_400),
            secs(39)
        ]
    );
}

#[test]
fn the_finder_waits_out_rate_limits_and_overloads_uncounted_until_the_deadline() {
    for reason in [
        RetryReason::HttpStatus(429),
        RetryReason::HttpStatus(503),
        RetryReason::HttpStatus(529),
        RetryReason::Overloaded,
    ] {
        let f = failure(reason);
        // 30 seconds at the middle of the band: 60 waits fill the 30 minute deadline exactly.
        let (w, why) = waits(&RetryPolicy::AGENT_FINDER, &[f; 61], 30);
        assert_eq!(w, vec![secs(30); 60], "{reason:?}");
        assert_eq!(why, Some(GiveUp::WaitOutDeadline), "{reason:?}");
    }
}

#[test]
fn a_wait_out_leaves_the_finders_counted_schedule_untouched() {
    let limit = failure(RetryReason::HttpStatus(429));
    let error = failure(RetryReason::HttpStatus(500));
    let (w, _) = waits(
        &RetryPolicy::AGENT_FINDER,
        &[limit, limit, error, error, error],
        30,
    );
    assert_eq!(w, vec![secs(30), secs(30), secs(2), secs(8), secs(30)]);
}

#[test]
fn the_finder_spreads_a_retry_after_upward_only_and_never_below_a_second() {
    let f = Failure {
        retry_after: Some(secs(7)),
        ..failure(RetryReason::HttpStatus(529))
    };
    let (low, _) = waits(&RetryPolicy::AGENT_FINDER, &[f], 0);
    let (high, _) = waits(&RetryPolicy::AGENT_FINDER, &[f], 20);
    assert_eq!(low, vec![secs(7)]);
    assert_eq!(high, vec![Duration::from_millis(8_400)]);
    let zero = Failure {
        retry_after: Some(Duration::ZERO),
        ..f
    };
    let (floor, _) = waits(&RetryPolicy::AGENT_FINDER, &[zero], 0);
    assert_eq!(floor, vec![secs(1)], "a wait-out waits a second at least");
}

#[test]
fn the_finder_follows_its_schedule_with_the_unjittered_network_steps() {
    let f = Failure {
        long_wait: true,
        ..failure(RetryReason::Network)
    };
    let (w, why) = waits(&RetryPolicy::AGENT_FINDER, &[f; 9], 0);
    let mut expected = vec![
        Duration::from_millis(1_400),
        Duration::from_millis(5_600),
        secs(21),
    ];
    expected.extend(NETWORK_WAIT_STEPS);
    assert_eq!(w, expected);
    assert_eq!(why, Some(GiveUp::NetworkWaitSpent));
    let reply_timeout = failure(RetryReason::Network);
    let (w, why) = waits(&RetryPolicy::AGENT_FINDER, &[reply_timeout; 4], 30);
    assert_eq!(
        w.len(),
        3,
        "a failure the long wait does not cover stops after the schedule"
    );
    assert_eq!(why, Some(GiveUp::ScheduleSpent));
}

// ─── the loop, on a paused clock ────────────────────────────────────────────────────────────

/// A control that sleeps on tokio's clock, counts the stop checks and stops when told.
struct Clocked {
    stop_at: Option<(Moment, u64)>,
    checks: AtomicU64,
    told: Mutex<Vec<(u32, Duration, Duration)>>,
}

impl Clocked {
    fn new(stop_at: Option<(Moment, u64)>) -> Self {
        Self {
            stop_at,
            checks: AtomicU64::new(0),
            told: Mutex::new(Vec::new()),
        }
    }
}

impl RetryControl for Clocked {
    type Stop = &'static str;

    fn sleep<'a>(&'a self, d: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(tokio::time::sleep(d))
    }

    fn stop(&self, at: Moment) -> Option<&'static str> {
        let n = self.checks.fetch_add(1, Ordering::SeqCst);
        match self.stop_at {
            Some((moment, check)) if moment == at && check == n => Some("stopped"),
            _ => None,
        }
    }

    fn random(&self) -> u64 {
        30
    }

    fn on_wait(&self, _record: &AttemptRecord, attempt: u32, delay: Duration, waited: Duration) {
        self.told
            .lock()
            .expect("lock")
            .push((attempt, delay, waited));
    }
}

/// Fails with `failures` in turn, then succeeds with the attempt number.
fn scripted(
    failures: Vec<Failure>,
) -> impl FnMut(u32) -> std::future::Ready<Attempt<u32, &'static str>> {
    move |n| {
        std::future::ready(match failures.get(n as usize) {
            Some(&failure) => Attempt::Retry {
                failure,
                record: AttemptRecord::default(),
                last: "failed",
            },
            None => Attempt::Done(n),
        })
    }
}

#[tokio::test(start_paused = true)]
async fn the_loop_sleeps_each_wait_on_the_clock_and_records_it_on_the_trail() {
    let control = Clocked::new(None);
    let started = tokio::time::Instant::now();
    let limited = Failure {
        retry_after: Some(secs(7)),
        ..failure(RetryReason::HttpStatus(429))
    };
    let outcome = run(
        &RetryPolicy::ENGINE,
        &control,
        scripted(vec![failure(RetryReason::Network), limited]),
    )
    .await;
    let Outcome::Done { value, trail } = outcome else {
        panic!("the third attempt succeeds")
    };
    assert_eq!(value, 2);
    assert_eq!(started.elapsed(), secs(2 + 7), "both waits were slept");
    assert_eq!(trail.len(), 2);
    assert_eq!(trail[0].wait_secs, Some(2));
    assert_eq!(trail[0].retry_after_secs, None);
    assert_eq!(trail[1].wait_secs, Some(7));
    assert_eq!(trail[1].retry_after_secs, Some(7));
    assert_eq!(
        *control.told.lock().expect("lock"),
        vec![(0, secs(2), Duration::ZERO), (1, secs(7), secs(2))],
        "each wait is announced with what was waited before it"
    );
}

#[tokio::test(start_paused = true)]
async fn the_loop_gives_up_with_the_last_failure_the_whole_trail_and_what_it_waited() {
    let control = Clocked::new(None);
    let outcome = run(
        &RetryPolicy::ENGINE,
        &control,
        scripted(vec![failure(RetryReason::Network); 9]),
    )
    .await;
    let Outcome::GaveUp {
        last,
        trail,
        why,
        waited,
    } = outcome
    else {
        panic!("the schedule runs out")
    };
    assert_eq!(last, "failed");
    assert_eq!(why, GiveUp::ScheduleSpent);
    assert_eq!(waited, secs(40));
    assert_eq!(trail.len(), 4, "the first try and three retries");
    assert_eq!(trail[3].wait_secs, None, "no wait after the last try");
}

#[tokio::test(start_paused = true)]
async fn a_stop_before_the_wait_ends_the_call_without_sleeping() {
    let control = Clocked::new(Some((Moment::BeforeWait, 0)));
    let started = tokio::time::Instant::now();
    let outcome = run(
        &RetryPolicy::AGENT_FINDER,
        &control,
        scripted(vec![failure(RetryReason::HttpStatus(429))]),
    )
    .await;
    let Outcome::Stopped { stop, trail, .. } = outcome else {
        panic!("stopped before the wait")
    };
    assert_eq!(stop, "stopped");
    assert_eq!(started.elapsed(), Duration::ZERO, "nothing was slept");
    assert_eq!(trail.len(), 1);
    assert_eq!(
        trail[0].wait_secs,
        Some(30),
        "the wait it would have made is recorded"
    );
}

#[tokio::test(start_paused = true)]
async fn a_stop_after_the_wait_ends_the_call_without_another_attempt() {
    let control = Clocked::new(Some((Moment::AfterWait, 1)));
    let sent = AtomicU64::new(0);
    let outcome = run(&RetryPolicy::ENGINE, &control, |n| {
        sent.fetch_add(1, Ordering::SeqCst);
        scripted(vec![failure(RetryReason::Network)])(n)
    })
    .await;
    assert!(matches!(outcome, Outcome::Stopped { .. }));
    assert_eq!(sent.load(Ordering::SeqCst), 1, "no second send");
}

#[tokio::test(start_paused = true)]
async fn an_attempt_that_says_stop_is_not_retried() {
    let control = Clocked::new(None);
    let outcome = run(&RetryPolicy::ENGINE, &control, |_n| {
        std::future::ready(Attempt::<u32, &str>::Stop {
            record: AttemptRecord::default(),
            last: "fatal",
        })
    })
    .await;
    let Outcome::GaveUp { why, trail, .. } = outcome else {
        panic!("gave up")
    };
    assert_eq!(why, GiveUp::NotRetryable);
    assert_eq!(trail.len(), 1);
    assert_eq!(
        control.checks.load(Ordering::SeqCst),
        0,
        "no wait, no stop check"
    );
}
