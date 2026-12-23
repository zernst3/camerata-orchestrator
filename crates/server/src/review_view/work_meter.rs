//! A work meter for the speed checks of the 30,000 site tests (#629).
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
pub(crate) struct Metered<R> {
    pub value: R,
    /// The reference units the meter thread finished while the work ran.
    pub units: u64,
    /// The wall time of the work, for the test's log only (never asserted).
    pub elapsed: Duration,
}

/// The reference unit: a fixed amount of string building, hashing and sorting, the kind of work
/// the composer does, and nothing of the product's code (a slower product cannot slow it).
pub(crate) fn reference_unit() -> usize {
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
pub(crate) fn metered<R>(work: impl FnOnce() -> R) -> Metered<R> {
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
fn reference_work(count: usize) {
    for _ in 0..count {
        black_box(reference_unit());
    }
}

#[test]
fn the_meter_counts_more_units_for_more_work() {
    // Ten times the work costs about ten times the units: the count follows the work.
    //
    // The scheduler can stall one of the two threads through most of a window, so a small
    // difference in work can vanish: 40 against 80 units flipped in one pair (#1102: 78 and 54)
    // and later in the medians of five pairs (50 and 41). So the difference is ten times, which
    // no stall seen so far comes near (the counts were off by at most 2.5 times), and the medians
    // of three interleaved pairs are compared. A meter that stopped following the work gives
    // both the same count and still fails every time.
    const PAIRS: usize = 3;
    const LITTLE: usize = 20;
    const MUCH: usize = 10 * LITTLE;
    let mut little = Vec::with_capacity(PAIRS);
    let mut much = Vec::with_capacity(PAIRS);
    for _ in 0..PAIRS {
        little.push(metered(|| reference_work(LITTLE)).units);
        much.push(metered(|| reference_work(MUCH)).units);
    }
    little.sort_unstable();
    much.sort_unstable();
    let little_median = little[PAIRS / 2];
    let much_median = much[PAIRS / 2];
    assert!(
        much_median > little_median,
        "medians: {little_median} units for {LITTLE}, {much_median} for {MUCH} \
         (all {little:?} and {much:?})"
    );
    // The larger work is not counted as nothing or as thousands.
    assert!(
        (20..=2_000).contains(&much_median),
        "median {much_median} units for {MUCH} (all {much:?})"
    );
}
