//! A work meter for the speed checks of the 30,000 site and row tests (#629, #1021).
//!
//! A speed check against a fixed wall time fails on a busy machine for reasons unrelated to the
//! code: the test waits for a core, not for the composer (a gate run at load 30 to 110 took the
//! tree view past its 2 s bound). The meter measures the work against a reference that the same
//! machine runs over the same window instead. While the measured work runs on the test's thread,
//! a second thread does a fixed reference unit again and again and counts the units it finishes.
//! The speed check is that count: the work must finish within a fixed number of reference units.
//! Load slows both threads over the same stretch of time, so it moves the count far less than it
//! moves the wall time; code that does more work raises the count whatever the load.
//!
//! The server's review view tests use it (`review_view/work_meter.rs` re-exports it), and so does
//! the cockpit core's 30,000 row held tree test (`held_tree/tests.rs`).
//!
//! Why not thread CPU time: the workspace forbids `unsafe` and has no crate that reads it. Why
//! not the fastest of several runs measured before or after: the Fix counts walk is one long
//! first read (a cache makes every later read a hit), so a reference measured at other moments
//! sees other load.

use std::collections::HashMap;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Barrier;
use std::time::{Duration, Instant};

/// What one metered piece of work gave, and what it cost.
pub struct Metered<R> {
    pub value: R,
    /// The reference units the meter thread finished while the work ran.
    pub units: u64,
    /// The wall time of the work, for the test's log only (never asserted).
    pub elapsed: Duration,
}

/// The reference unit: a fixed amount of string building, hashing and sorting, the kind of work
/// the composer does, and nothing of the product's code (a slower product cannot slow it).
pub fn reference_unit() -> usize {
    let mut by_place: HashMap<String, Vec<u32>> = HashMap::new();
    for i in 0..2_000u32 {
        by_place
            .entry(format!("src/mod{}/file{}.rs:{}", i % 97, i / 7, i))
            .or_default()
            .push(i);
    }
    let mut places: Vec<&String> = by_place.keys().collect();
    places.sort();
    places.len()
}

/// Run `work` on this thread while a meter thread counts reference units over the same window.
pub fn metered<R>(work: impl FnOnce() -> R) -> Metered<R> {
    let stop = AtomicBool::new(false);
    // Both threads are running before the work starts, so the meter covers the whole window.
    let both_running = Barrier::new(2);
    std::thread::scope(|s| {
        let meter = s.spawn(|| {
            both_running.wait();
            let mut units = 0u64;
            while !stop.load(Ordering::Acquire) {
                black_box(reference_unit());
                units += 1;
            }
            units
        });
        both_running.wait();
        let started = Instant::now();
        let value = work();
        let elapsed = started.elapsed();
        stop.store(true, Ordering::Release);
        let units = meter.join().expect("the meter thread finished");
        Metered {
            value,
            units,
            elapsed,
        }
    })
}

/// `count` reference units, the measured work of the meter's own test.
#[cfg(test)]
fn reference_work(count: usize) {
    for _ in 0..count {
        black_box(reference_unit());
    }
}

#[test]
fn the_meter_counts_more_units_for_more_work() {
    // The same work twice over costs about twice the units: the count follows the work.
    //
    // One pair can flip on a loaded runner: the scheduler can stall one thread through most of
    // one window and not the other (#1102 saw 78 units for 40 and 54 for 80). So the pairs run
    // interleaved, five times, and the medians are compared. A stall would have to hit three of
    // the five windows the same way to flip them, while a meter that stopped following the work
    // still fails every time.
    const PAIRS: usize = 5;
    let mut once = Vec::with_capacity(PAIRS);
    let mut twice = Vec::with_capacity(PAIRS);
    for _ in 0..PAIRS {
        once.push(metered(|| reference_work(40)).units);
        twice.push(metered(|| reference_work(80)).units);
    }
    once.sort_unstable();
    twice.sort_unstable();
    let once_median = once[PAIRS / 2];
    let twice_median = twice[PAIRS / 2];
    assert!(
        twice_median > once_median,
        "medians: {once_median} units for 40, {twice_median} for 80 (all {once:?} and {twice:?})"
    );
    // Work of 40 reference units is not counted as nothing or as thousands.
    assert!(
        (4..=400).contains(&once_median),
        "median {once_median} units for 40 (all {once:?})"
    );
}
