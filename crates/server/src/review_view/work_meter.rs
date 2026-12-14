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
#[cfg(test)]
use std::sync::{Condvar, Mutex};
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

/// How the meter thread is told whether to run another reference unit (#1102).
///
/// The meter's counting loop (start together, count until told to stop, hand the count back) is
/// one piece of code. Production paces it by the wall clock: it runs flat out until the work
/// ends. A test paces it by a count it controls, so the units it reads back are exact and no
/// timing can flip them.
pub(crate) trait MeterPace: Sync {
    /// Wait until one more unit may run (true) or the meter must stop (false).
    fn next_unit(&self) -> bool;
    /// The work is over: no unit after the ones already allowed.
    fn finish(&self);
}

/// Runs flat out until the work ends. This is what the speed checks use.
struct FreeRunning {
    stop: AtomicBool,
}

impl FreeRunning {
    fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
        }
    }
}

impl MeterPace for FreeRunning {
    fn next_unit(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
    }
    fn finish(&self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Run `work` on this thread while a meter thread counts reference units over the same window.
pub(crate) fn metered<R>(work: impl FnOnce() -> R) -> Metered<R> {
    metered_with(&FreeRunning::new(), |_| work())
}

/// Tells the meter to stop when it is dropped, so a panic in the work (which unwinds past the
/// normal call to `finish`) cannot leave the meter thread running and the scope waiting for it.
struct FinishOnDrop<'a, P: MeterPace>(&'a P);

impl<P: MeterPace> Drop for FinishOnDrop<'_, P> {
    fn drop(&mut self) {
        self.0.finish();
    }
}

/// The counting loop, with the pace as a parameter. `work` gets the pace so a test can allow
/// units from inside it; production work ignores it.
pub(crate) fn metered_with<P: MeterPace, R>(pace: &P, work: impl FnOnce(&P) -> R) -> Metered<R> {
    // Both threads are running before the work starts, so the meter covers the whole window.
    let both_running = Barrier::new(2);
    std::thread::scope(|s| {
        let meter = s.spawn(|| {
            both_running.wait();
            let mut units = 0u64;
            while pace.next_unit() {
                black_box(reference_unit());
                units += 1;
            }
            units
        });
        let stop_meter = FinishOnDrop(pace);
        both_running.wait();
        let started = Instant::now();
        let value = work(pace);
        let elapsed = started.elapsed();
        drop(stop_meter);
        let units = meter.join().expect("the meter thread finished");
        Metered {
            value,
            units,
            elapsed,
        }
    })
}

/// A pace that allows exactly the units the test grants. The meter thread runs one reference
/// unit per grant, so the count is the grants and the wall time cannot change it.
#[cfg(test)]
struct Granted {
    state: Mutex<(u64, bool)>,
    changed: Condvar,
}

#[cfg(test)]
impl Granted {
    fn new() -> Self {
        Self {
            state: Mutex::new((0, false)),
            changed: Condvar::new(),
        }
    }
    fn grant(&self, units: u64) {
        self.state.lock().expect("the pace lock").0 += units;
        self.changed.notify_all();
    }
}

#[cfg(test)]
impl MeterPace for Granted {
    fn next_unit(&self) -> bool {
        let mut state = self.state.lock().expect("the pace lock");
        // Every grant is run before the meter stops, so none is lost to a late finish.
        while state.0 == 0 && !state.1 {
            state = self.changed.wait(state).expect("the pace lock");
        }
        if state.0 > 0 {
            state.0 -= 1;
            true
        } else {
            false
        }
    }
    fn finish(&self) {
        self.state.lock().expect("the pace lock").1 = true;
        self.changed.notify_all();
    }
}

/// The work: `reference_units` of the reference unit, each one granted to the meter as it ends.
#[cfg(test)]
fn granting_work(reference_units: u64) -> impl FnOnce(&Granted) {
    move |pace| {
        for _ in 0..reference_units {
            black_box(reference_unit());
            pace.grant(1);
        }
    }
}

#[test]
fn the_meter_counts_more_units_for_more_work() {
    // The count follows the work, exactly: the meter thread runs one unit per unit of work, so
    // 40 units of work read 40 and twice the work reads 80. No wall time is read, so a slow run
    // cannot flip the order (#1102).
    let once = metered_with(&Granted::new(), granting_work(40));
    let twice = metered_with(&Granted::new(), granting_work(80));
    assert_eq!(once.units, 40, "{} units for 40", once.units);
    assert_eq!(twice.units, 80, "{} units for 80", twice.units);
    assert!(
        twice.units > once.units,
        "{} units for 40, {} for 80",
        once.units,
        twice.units
    );
}

#[test]
fn work_that_grants_nothing_is_counted_as_nothing() {
    let none = metered_with(&Granted::new(), granting_work(0));
    assert_eq!(none.units, 0);
}

#[test]
fn the_free_running_pace_runs_until_finished_and_then_stops() {
    // Deterministic: no unit count is read, only the gate the production meter uses.
    let pace = FreeRunning::new();
    assert!(
        pace.next_unit(),
        "a meter that was not stopped keeps running"
    );
    pace.finish();
    assert!(!pace.next_unit(), "a finished meter stops");
}

#[test]
fn the_production_meter_hands_back_the_value_of_the_work() {
    // The count of a free running meter depends on the machine, so only the value is checked.
    let metered = metered(|| 7);
    assert_eq!(metered.value, 7);
}

/// The free running pace with a count of its own, so a test can wait on units and not on a clock.
#[cfg(test)]
struct CountedFreeRunning {
    inner: FreeRunning,
    /// Units the meter thread has been allowed to start.
    started: std::sync::atomic::AtomicU64,
    /// The meter thread was told to stop (or was never allowed to run).
    ended: AtomicBool,
}

#[cfg(test)]
impl MeterPace for CountedFreeRunning {
    fn next_unit(&self) -> bool {
        let go = self.inner.next_unit();
        if go {
            self.started.fetch_add(1, Ordering::AcqRel);
        } else {
            self.ended.store(true, Ordering::Release);
        }
        go
    }
    fn finish(&self) {
        self.inner.finish();
    }
}

#[test]
fn the_production_pace_counts_at_least_the_units_it_was_waited_for() {
    // The free running meter is the one the speed checks use. The work waits on a count and not
    // on a clock: it ends once the meter has started 40 units, or once the meter has ended (a
    // meter that never runs must fail the assert below, not hang the test). Every unit started is
    // finished before the meter thread returns, so the count is at least 40.
    let pace = CountedFreeRunning {
        inner: FreeRunning::new(),
        started: std::sync::atomic::AtomicU64::new(0),
        ended: AtomicBool::new(false),
    };
    let metered = metered_with(&pace, |pace| {
        while pace.started.load(Ordering::Acquire) < 40 && !pace.ended.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
    });
    assert!(
        metered.units >= 40,
        "{} units for a work that waited for 40",
        metered.units
    );
}

#[test]
fn a_panic_in_the_work_fails_the_call_and_does_not_hang_it() {
    // The meter thread must be told to stop when the work panics, or the scope waits for it for
    // ever. The call runs on its own thread so a hang is reported as a failure. The wait is a
    // watchdog far above the instant a working call takes; it is never part of what is counted.
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(|| {
            metered_with(&Granted::new(), |_| -> u64 { panic!("the work failed") })
        });
        let _ = done.send(outcome.is_err());
    });
    let panicked = finished
        .recv_timeout(Duration::from_secs(60))
        .expect("a panic in the work hung the meter instead of failing the call");
    assert!(panicked, "the panic of the work reached the caller");
}
