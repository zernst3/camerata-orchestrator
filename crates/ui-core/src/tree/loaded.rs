//! The groups the table has read, with a stamp that is another one after every change.
//!
//! The numbers on the buttons and filters are counted over every row read. They depend on the
//! rows and the view and never on the cursor, so a key press must not count them again. What they
//! were counted from is told by [`LoadedGroups::stamp`]: the map can only be changed through
//! [`std::ops::DerefMut`], which takes a new stamp, so no change can be missed.

use std::collections::btree_map::{BTreeMap, Iter};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};

use super::state::LoadedSites;

#[derive(Debug, Clone, Default)]
pub struct LoadedGroups {
    groups: BTreeMap<String, LoadedSites>,
    stamp: u64,
}

impl LoadedGroups {
    /// Equal stamps are equal rows. 0 is a table that has read nothing.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }
}

impl Deref for LoadedGroups {
    type Target = BTreeMap<String, LoadedSites>;

    fn deref(&self) -> &Self::Target {
        &self.groups
    }
}

impl DerefMut for LoadedGroups {
    fn deref_mut(&mut self) -> &mut Self::Target {
        static LAST: AtomicU64 = AtomicU64::new(0);
        self.stamp = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        &mut self.groups
    }
}

impl PartialEq for LoadedGroups {
    fn eq(&self, other: &Self) -> bool {
        self.stamp == other.stamp || self.groups == other.groups
    }
}

impl<'a> IntoIterator for &'a LoadedGroups {
    type Item = (&'a String, &'a LoadedSites);
    type IntoIter = Iter<'a, String, LoadedSites>;

    fn into_iter(self) -> Self::IntoIter {
        self.groups.iter()
    }
}

/// The last value made and what it was made from: made again only when that is another.
#[derive(Debug)]
pub struct Kept<K, V>(Option<(K, V)>);

impl<K, V> Default for Kept<K, V> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: PartialEq, V: Clone> Kept<K, V> {
    pub fn get(&mut self, from: K, make: impl FnOnce() -> V) -> V {
        match &self.0 {
            Some((had, value)) if *had == from => value.clone(),
            _ => {
                let value = make();
                self.0 = Some((from, value.clone()));
                value
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_change_the_groups_takes_a_new_stamp_and_reading_takes_none() {
        let mut groups = LoadedGroups::default();
        let mut last = groups.stamp();
        let mut changed = |groups: &LoadedGroups| {
            let was = std::mem::replace(&mut last, groups.stamp());
            was != last
        };
        groups.insert("a".into(), LoadedSites::default());
        assert!(changed(&groups));
        groups.entry("a".into()).or_default().total = 3;
        assert!(changed(&groups));
        for held in groups.values_mut() {
            held.stale = true;
        }
        assert!(changed(&groups));
        let _ = (groups.get("a"), groups.values().count(), groups.clone());
        assert!(!changed(&groups));
        groups.remove("a");
        assert!(changed(&groups));
    }

    #[test]
    fn a_kept_value_is_made_again_only_for_another_source() {
        let mut kept = Kept::default();
        let mut made = 0;
        for from in [1, 1, 1, 2, 2, 1] {
            let got = kept.get(from, || {
                made += 1;
                from * 10
            });
            assert_eq!(got, from * 10);
        }
        assert_eq!(made, 3);
    }
}
