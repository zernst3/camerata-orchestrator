//! Bindings visible in part of a file: a client stored in a local variable is that client only
//! inside its function, so two functions that each make a `client` of a different SDK do not
//! hide each other's calls.

use std::collections::HashMap;
use std::ops::Range;

/// Values stored under an expression (`client`, `this.client`, `self.client`), each visible in
/// a byte range of the file.
#[derive(Debug)]
pub(crate) struct Scoped<T> {
    by_key: HashMap<String, Vec<(Range<usize>, T)>>,
}

impl<T> Default for Scoped<T> {
    fn default() -> Self {
        Scoped {
            by_key: HashMap::new(),
        }
    }
}

impl<T: Copy> Scoped<T> {
    pub(crate) fn insert(&mut self, key: String, visible: Range<usize>, value: T) {
        self.by_key.entry(key).or_default().push((visible, value));
    }

    /// The value of `key` visible at byte `at`: the one with the innermost range. Among equal
    /// ranges, the last one stored (the later assignment).
    pub(crate) fn get(&self, key: &str, at: usize) -> Option<T> {
        self.by_key
            .get(key)?
            .iter()
            .filter(|(range, _)| range.contains(&at))
            .min_by_key(|(range, _)| range.len())
            .map(|(_, value)| *value)
    }
}

/// The whole file.
pub(crate) const EVERYWHERE: Range<usize> = 0..usize::MAX;
