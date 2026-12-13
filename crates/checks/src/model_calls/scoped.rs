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

impl<T: Clone> Scoped<T> {
    pub(crate) fn insert(&mut self, key: String, visible: Range<usize>, value: T) {
        self.by_key.entry(key).or_default().push((visible, value));
    }

    /// Every value of `key` visible at byte `at` with the innermost range, in the order they
    /// were stored. Values tied at that range are all returned: `if a: client = OpenAI() else:
    /// client = Anthropic()` stores two values with the same range, and the code may reach the
    /// call with either. Empty when nothing is stored under `key` at `at`.
    pub(crate) fn get(&self, key: &str, at: usize) -> Vec<T> {
        let Some(stored) = self.by_key.get(key) else {
            return Vec::new();
        };
        let visible: Vec<&(Range<usize>, T)> = stored
            .iter()
            .filter(|(range, _)| range.contains(&at))
            .collect();
        let Some(innermost) = visible.iter().map(|(range, _)| range.len()).min() else {
            return Vec::new();
        };
        visible
            .into_iter()
            .filter(|(range, _)| range.len() == innermost)
            .map(|(_, value)| value.clone())
            .collect()
    }
}

/// The whole file.
pub(crate) const EVERYWHERE: Range<usize> = 0..usize::MAX;
