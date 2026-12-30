//! The functions the code of one tool goes through, and the fields each of them gets. A function
//! that several tools call reads for each of them only what its call gives.

use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;

/// The fields a function gets one by one. `None`: the arguments as a whole, or a tool call.
pub(super) type Only = Option<BTreeSet<String>>;

pub(super) struct Entered<A> {
    seen: HashMap<A, Only>,
    /// What the function that is looked at gets.
    pub(super) only: Only,
}

impl<A> Default for Entered<A> {
    fn default() -> Self {
        Entered {
            seen: HashMap::new(),
            only: None,
        }
    }
}

impl<A: Copy + Eq + Hash> Entered<A> {
    pub(super) fn has(&self, function: A) -> bool {
        self.seen.contains_key(&function)
    }

    /// Go into `function`. True when it was not looked at with all of these fields before.
    pub(super) fn enter(&mut self, function: A) -> bool {
        match (self.seen.get_mut(&function), &self.only) {
            (Some(None), _) => false,
            (Some(Some(before)), Some(now)) => {
                let is_new = !now.is_subset(before);
                before.extend(now.iter().cloned());
                is_new
            }
            _ => {
                self.seen.insert(function, self.only.clone());
                true
            }
        }
    }

    /// Whether a name for the field `key` in this function may stand for one of this tool.
    pub(super) fn gets(&self, key: &str) -> bool {
        self.only.as_ref().is_none_or(|only| only.contains(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_function_is_looked_at_again_for_another_field() {
        let mut entered = Entered::default();
        let mut with = |keys: Option<&[&str]>| {
            entered.only = keys.map(|keys| keys.iter().map(|k| k.to_string()).collect());
            entered.enter(1)
        };
        assert!(with(Some(&["id"])));
        assert!(!with(Some(&["id"])));
        assert!(with(Some(&["port"])));
        assert!(!with(Some(&["id", "port"])));
        assert!(with(None));
        assert!(!with(None) && !with(Some(&["name"])));
    }
}
