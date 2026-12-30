//! The keys, and those with one end in the code. Nothing here says that something is wrong.

use std::collections::BTreeMap;

use super::form::{Act, Store, StoredEnds};
use super::near::meets;
use crate::client_server::Place;

/// What is missing at the other end of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Written, and no file that is read reads it.
    Written,
    /// Read, and no file that is read writes it.
    Read,
    /// Removed, and no file that is read writes it.
    Removed,
}

/// A key with one end in the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooseEnd {
    pub store: Store,
    pub key: String,
    pub side: Side,
    /// The first place that uses it so.
    pub place: Place,
}

/// What is done with one key, by the first place that does it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ends {
    pub(super) store: Store,
    pub(super) key: String,
    pub(super) written: Option<Place>,
    pub(super) read: Option<Place>,
    pub(super) removed: Option<Place>,
    /// Whether this key, or one it may become, is written, read and removed.
    pub(super) is_written: bool,
    pub(super) is_read: bool,
    pub(super) is_removed: bool,
    /// The missing end is only one that a key with a gap may become: that key, and its place.
    pub(super) fits: Option<(String, Place)>,
}

/// Every key, each store by itself, in the order of the code.
pub(super) fn keys(ends: &StoredEnds) -> Vec<Ends> {
    let mut keys: Vec<Ends> = Vec::new();
    let mut known: BTreeMap<(Store, &str), usize> = BTreeMap::new();
    for one in &ends.uses {
        let index = *known.entry((one.store, &one.key)).or_insert_with(|| {
            keys.push(Ends {
                store: one.store,
                key: one.key.clone(),
                written: None,
                read: None,
                removed: None,
                is_written: false,
                is_read: false,
                is_removed: false,
                fits: None,
            });
            keys.len() - 1
        });
        let found = &mut keys[index];
        let (place, is_done) = match one.act {
            Act::Write => (&mut found.written, &mut found.is_written),
            Act::Read => (&mut found.read, &mut found.is_read),
            Act::Remove => (&mut found.removed, &mut found.is_removed),
        };
        place.get_or_insert_with(|| one.place.clone());
        *is_done = true;
    }
    // Uses that are made at one place of the code belong together whatever stands in the gap.
    let is_one_place = |one: &Ends, other: &Ends, act: Act| {
        let of = |key: &Ends| -> Vec<&super::form::StoredUse> {
            let uses = ends.uses.iter();
            uses.filter(|u| u.store == key.store && u.key == key.key)
                .collect()
        };
        let there = of(other);
        let there: Vec<_> = there.into_iter().filter(|u| u.act == act).collect();
        of(one)
            .iter()
            .any(|a| there.iter().any(|b| a.is_named_as(b)))
    };
    // Only a key with a gap can meet one that is written in another way.
    let with_gap: Vec<usize> = (0..keys.len())
        .filter(|at| keys[*at].key.contains("{}"))
        .collect();
    for gap in with_gap {
        for other in 0..keys.len() {
            crate::ends_stop::look();
            #[cfg(test)]
            crate::ends_shared::steps::add(1);
            let is_one = gap != other
                && keys[gap].store == keys[other].store
                && meets(&keys[gap].key, &keys[other].key);
            if is_one {
                for (to, from) in [(gap, other), (other, gap)] {
                    let missing = match (&keys[to].written, &keys[to].read) {
                        (Some(_), None) if !keys[to].is_read => Some((Act::Read, &keys[from].read)),
                        (None, Some(_)) if !keys[to].is_written => {
                            Some((Act::Write, &keys[from].written))
                        }
                        _ => None,
                    };
                    if let (false, Some((act, Some(place)))) =
                        (keys[to].key.contains("{}"), missing)
                    {
                        if !is_one_place(&keys[to], &keys[from], act) {
                            keys[to].fits = Some((keys[from].key.clone(), place.clone()));
                        }
                    }
                    keys[to].is_written |= keys[from].written.is_some();
                    keys[to].is_read |= keys[from].read.is_some();
                    keys[to].is_removed |= keys[from].removed.is_some();
                }
            }
        }
    }
    keys
}

/// The keys with one end.
pub(super) fn loose(ends: &StoredEnds) -> Vec<LooseEnd> {
    keys(ends).iter().filter_map(Ends::loose).collect()
}

impl Ends {
    /// The key as one with one end, when its other end only fits a gap.
    pub(super) fn fitting(&self) -> Option<LooseEnd> {
        self.fits.as_ref()?;
        let (side, place) = match (&self.written, &self.read) {
            (Some(place), None) => (Side::Written, place),
            (None, Some(place)) => (Side::Read, place),
            _ => return None,
        };
        Some(LooseEnd {
            store: self.store,
            key: self.key.clone(),
            side,
            place: place.clone(),
        })
    }

    /// The key as one with one end, when it is.
    pub(super) fn loose(&self) -> Option<LooseEnd> {
        let (side, place) = match (&self.written, &self.read, &self.removed) {
            (Some(place), ..) if !self.is_read => (Side::Written, place),
            // One that is read as well is named once.
            (None, Some(place), _) if !self.is_written => (Side::Read, place),
            (None, None, Some(place)) if !self.is_written => (Side::Removed, place),
            _ => return None,
        };
        Some(LooseEnd {
            store: self.store,
            key: self.key.clone(),
            side,
            place: place.clone(),
        })
    }
}
