//! Independent work of an export, done side by side (#1715).
//!
//! Every piece of work gives its own answer and the answers come back in the order the work was
//! handed in, so what the gate says never depends on which piece was done first. A piece that
//! panics stops the caller: a check that broke is never a check that passed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::reading;
use super::report::{CheckId, GateReport, Problem};

/// One piece of work.
pub(crate) type Work<'a, T> = Box<dyn FnOnce() -> T + Send + 'a>;

/// How many threads share the work: what the machine has, and never so many that the files being
/// read on each of them fill its memory.
fn threads_for(pieces: usize) -> usize {
    const MOST: usize = 8;
    #[cfg(test)]
    if one_by_one::is_on() {
        return 1;
    }
    std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(MOST)
        .min(pieces)
}

/// Do every piece of `work` and give their answers in its order. Each piece sees the files its
/// caller has read ([`reading`]).
pub(crate) fn side_by_side<T: Send + Sync>(work: Vec<Work<'_, T>>) -> Vec<T> {
    let threads = threads_for(work.len());
    if threads < 2 {
        return work.into_iter().map(|piece| piece()).collect();
    }
    let pieces: Vec<Mutex<Option<Work<'_, T>>>> =
        work.into_iter().map(|w| Mutex::new(Some(w))).collect();
    let answers: Vec<OnceLock<T>> = pieces.iter().map(|_| OnceLock::new()).collect();
    let next = AtomicUsize::new(0);
    let shared = reading::shared();
    std::thread::scope(|scope| {
        let help = || {
            scope.spawn(|| {
                let _reading = reading::join(shared.clone());
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(piece) = pieces.get(at) else { break };
                    let piece = piece.lock().unwrap_or_else(PoisonError::into_inner).take();
                    if let Some(piece) = piece {
                        let _ = answers[at].set(piece());
                    }
                }
                counted::here()
            })
        };
        let helpers: Vec<_> = (0..threads).map(|_| help()).collect();
        for helper in helpers {
            counted::add(
                &helper
                    .join()
                    .unwrap_or_else(|p| std::panic::resume_unwind(p)),
            );
        }
    });
    answers
        .into_iter()
        .filter_map(OnceLock::into_inner)
        .collect()
}

/// Do three pieces of work side by side, each with an answer of its own kind.
pub(crate) fn three<A: Send, B: Send, C: Send>(
    a: impl FnOnce() -> A + Send,
    b: impl FnOnce() -> B + Send,
    c: impl FnOnce() -> C,
) -> (A, B, C) {
    if threads_for(3) < 2 {
        return (a(), b(), c());
    }
    std::thread::scope(|scope| {
        let a = scope.spawn(|| (a(), counted::here()));
        let b = scope.spawn(|| (b(), counted::here()));
        let c = c();
        let (a, by_a) = a.join().unwrap_or_else(|p| std::panic::resume_unwind(p));
        let (b, by_b) = b.join().unwrap_or_else(|p| std::panic::resume_unwind(p));
        counted::add(&by_a);
        counted::add(&by_b);
        (a, b, c)
    })
}

/// The work that tests count on their own thread: what a helping thread counted is added to the
/// thread it helped, so a test that bounds the work still sees all of it.
#[cfg(test)]
mod counted {
    use crate::report_export::rule_results::work;
    use crate::xlsx_export::{add_fix_folds, fix_folds, framework_item_builds};

    pub(super) struct Counted {
        folds: usize,
        item_builds: usize,
        rules: (usize, usize, usize),
    }

    pub(super) fn here() -> Counted {
        Counted {
            folds: fix_folds(),
            item_builds: framework_item_builds::taken(),
            rules: work::seen(),
        }
    }

    pub(super) fn add(by: &Counted) {
        add_fix_folds(by.folds);
        framework_item_builds::add(by.item_builds);
        work::add(by.rules);
    }
}

/// Nothing is counted outside a test.
#[cfg(not(test))]
mod counted {
    pub(super) fn here() {}

    pub(super) fn add((): &()) {}
}

/// A test's way to have the same work done one piece after the other, to hold the two against each
/// other.
#[cfg(test)]
pub(crate) mod one_by_one {
    use std::cell::Cell;

    thread_local!(static ON: Cell<bool> = const { Cell::new(false) });

    pub(super) fn is_on() -> bool {
        ON.get()
    }

    /// `work` with everything in it done on this thread alone.
    pub(crate) fn run<T>(work: impl FnOnce() -> T) -> T {
        ON.set(true);
        let done = work();
        ON.set(false);
        done
    }
}

/// The checks of one pass, each a function of the package alone, in the order their problems are
/// listed. A check may be added in several parts; it is done when all of them are.
#[derive(Default)]
pub(super) struct Checks<'a>(Vec<(CheckId, Work<'a, Vec<Problem>>)>);

impl<'a> Checks<'a> {
    /// Add a check, or a further part of one.
    pub fn add(&mut self, check: CheckId, run: impl FnOnce() -> Vec<Problem> + Send + 'a) {
        self.0.push((check, Box::new(run)));
    }

    /// Run every check and report them all. `done` hears after each check how many of how many are
    /// done.
    pub fn run(self, done: impl Fn(usize, usize) + Sync) -> GateReport {
        let mut open: Vec<(CheckId, usize)> = Vec::new();
        for (check, _) in &self.0 {
            match open.iter_mut().find(|(c, _)| c == check) {
                Some((_, parts)) => *parts += 1,
                None => open.push((*check, 1)),
            }
        }
        let of = open.len();
        done(0, of);
        let open = Mutex::new(open);
        let one_done = |check: CheckId| {
            let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, parts)) = open.iter_mut().find(|(c, _)| *c == check) {
                *parts -= 1;
            }
            open.retain(|(_, parts)| *parts > 0);
            done(of - open.len(), of);
        };
        let one_done = &one_done;
        let work: Vec<Work<'_, (CheckId, Vec<Problem>)>> = self
            .0
            .into_iter()
            .map(|(check, run)| -> Work<'_, (CheckId, Vec<Problem>)> {
                Box::new(move || {
                    let problems = run();
                    one_done(check);
                    (check, problems)
                })
            })
            .collect();
        let mut report = GateReport::default();
        for (check, problems) in side_by_side(work) {
            report.record(check, problems);
        }
        report.sorted()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_come_back_in_the_order_of_the_work() {
        let work: Vec<Work<'_, usize>> = (0..200usize)
            .map(|i| -> Work<'_, usize> {
                Box::new(move || {
                    // The first pieces take longest, so they are done last.
                    std::thread::sleep(std::time::Duration::from_micros(200 - i as u64));
                    i
                })
            })
            .collect();
        assert_eq!(side_by_side(work), (0..200).collect::<Vec<_>>());
        assert!(side_by_side::<usize>(Vec::new()).is_empty());
    }

    /// The files a check reads on another thread are the ones its caller has read.
    #[test]
    fn the_helping_threads_share_the_readings_of_their_caller() {
        let bytes = br#"[1, 2, 3]"#.to_vec();
        let readings = reading::Readings::default();
        let member = super::super::sweeps::Member::new("a.json", &bytes);
        let _pass = reading::Pass::over(&[&member], &readings);
        let bytes = &bytes;
        let work: Vec<Work<'_, _>> = (0..32)
            .map(|_| -> Work<'_, _> { Box::new(|| reading::json_of(bytes).expect("it parses")) })
            .collect();
        let read = side_by_side(work);
        assert!(read.iter().all(|doc| std::sync::Arc::ptr_eq(doc, &read[0])));
        assert_eq!(readings.work.of(reading::Work::JsonRead), 1);
    }

    #[test]
    #[should_panic(expected = "this piece breaks")]
    fn a_piece_that_breaks_stops_the_caller() {
        let work: Vec<Work<'_, usize>> = (0..4usize)
            .map(|i| -> Work<'_, usize> {
                Box::new(move || {
                    assert_ne!(i, 2, "this piece breaks");
                    i
                })
            })
            .collect();
        side_by_side(work);
    }
}
