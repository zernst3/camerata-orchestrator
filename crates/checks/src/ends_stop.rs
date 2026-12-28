//! A sign to stop for a comparison of two ends (#1808) that takes too long.
//!
//! Nobody can end a thread from outside. So whoever starts a comparison keeps a [`Stop`], and the
//! long loops look at it with [`look`]. Once it is given, the comparison leaves at its next look:
//! it unwinds, as a crash does, but nothing is written to stderr. Without a sign, `look` does
//! nothing.
//!
//! One step that has no loop of ours in it is not cut short: reading the tree of one file, or one
//! search through a text. Files have a limit in size, so such a step has one in time.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// How many looks there are to one that asks the sign. A look stands in the innermost loops.
const EVERY: u32 = 1024;

thread_local! {
    static LEFT: Cell<u32> = const { Cell::new(EVERY) };
    static SIGN: RefCell<Option<Stop>> = const { RefCell::new(None) };
}

/// The sign. All clones are the same one.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

/// What a comparison unwinds with.
struct Stopped;

impl Stop {
    /// Ask everything that works under this sign to stop.
    pub fn give(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn is_given(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Run `work` under this sign. It unwinds when the sign is given before the work is done.
    pub fn over<T>(&self, work: impl FnOnce() -> T) -> T {
        under(Some(self.clone()), work)
    }
}

/// The sign of this thread, to hand it to threads that help.
pub(crate) fn sign() -> Option<Stop> {
    SIGN.with_borrow(Clone::clone)
}

/// Run `work` under `sign`, and put back the one before, also when the work unwinds.
pub(crate) fn under<T>(sign: Option<Stop>, work: impl FnOnce() -> T) -> T {
    struct Before(Option<Stop>);
    impl Drop for Before {
        fn drop(&mut self) {
            SIGN.set(self.0.take());
        }
    }
    let _before = Before(SIGN.replace(sign));
    look_now();
    work()
}

/// For the innermost loops: leaves the comparison when the sign to stop is given.
#[inline]
pub(crate) fn look() {
    let left = LEFT.get();
    if left > 0 {
        return LEFT.set(left - 1);
    }
    LEFT.set(EVERY);
    look_now();
}

/// The same for a loop whose steps are long, such as one over files.
pub(crate) fn look_now() {
    let is_given = SIGN.with_borrow(|sign| sign.as_ref().is_some_and(Stop::is_given));
    // What is put away while the thread unwinds may look too, and must not unwind again.
    if is_given && !std::thread::panicking() {
        std::panic::resume_unwind(Box::new(Stopped));
    }
}

#[cfg(test)]
mod tests;
