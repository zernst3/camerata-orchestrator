//! A value behind a lock that knows when it was last open to change (#1172).
//!
//! The kept review ([`crate::kept_review`]) must never show an old decision, so it asks each store
//! it read from whether anything could have changed since. A store that had to remember to say so
//! at every write would one day forget. Here the guard says it: taking the value for change
//! ([`std::ops::DerefMut`]) gives the lock a new [`Stamp`], whatever the caller then does with it,
//! so a write path added later is covered the day it is written.
//!
//! A stamp is unique in the process. Two stores never share one, so a store opened again (or
//! swapped for another) never answers for the one before it.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One state of one [`Stamped`] value. Equal stamps are the same value, unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp(u64);

impl Stamp {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// `T` behind a lock, with the stamp of its last change.
#[derive(Debug)]
pub(crate) struct Stamped<T>(Mutex<(Stamp, T)>);

impl<T> Stamped<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Mutex::new((Stamp::next(), value)))
    }

    /// Lock the value. A lock a panicking thread left behind is taken over, as the stores do.
    pub(crate) fn lock(&self) -> StampedGuard<'_, T> {
        StampedGuard(self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The stamp of the value now. It waits for a change in progress, so a stamp read after a
    /// write answered is the stamp of what that write left.
    pub(crate) fn stamp(&self) -> Stamp {
        self.lock().0 .0
    }
}

impl<T: Default> Default for Stamped<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

/// The locked value. Reading it keeps the stamp; opening it for change gives it a new one.
pub(crate) struct StampedGuard<'a, T>(MutexGuard<'a, (Stamp, T)>);

impl<T> Deref for StampedGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0 .1
    }
}

impl<T> DerefMut for StampedGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0 .0 = Stamp::next();
        &mut self.0 .1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_keeps_the_stamp_and_opening_for_change_gives_a_new_one() {
        let value = Stamped::new(vec![1]);
        let first = value.stamp();
        assert_eq!(value.lock().len(), 1);
        assert_eq!(value.stamp(), first, "a read changes nothing");
        value.lock().push(2);
        let second = value.stamp();
        assert_ne!(second, first, "a change is seen");
        // Opened for change and left as it was: still a new stamp, never a missed change.
        value.lock().retain(|_| true);
        assert_ne!(value.stamp(), second);
    }

    #[test]
    fn two_values_never_share_a_stamp() {
        let (a, b) = (Stamped::new(1), Stamped::new(1));
        assert_ne!(a.stamp(), b.stamp());
        assert_ne!(Stamped::<u8>::default().stamp(), a.stamp());
    }

    #[test]
    fn a_stamp_waits_for_a_change_in_progress() {
        let value = std::sync::Arc::new(Stamped::new(0));
        let before = value.stamp();
        let mut open = value.lock();
        let reader = {
            let value = value.clone();
            std::thread::spawn(move || value.stamp())
        };
        *open = 1;
        drop(open);
        assert_ne!(reader.join().expect("the reader ran"), before);
    }
}
