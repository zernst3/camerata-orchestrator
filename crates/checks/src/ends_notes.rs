//! What a comparison of two ends could not say, for the person who reads the result: one line for
//! each cause with its number and its places, never one line for each name.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::client_server::Place;

/// One cause and everything it holds back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// Always a fixed text, so nothing of a file can get out through it.
    pub cause: &'static str,
    pub count: usize,
    /// Each place once.
    pub places: Vec<Place>,
}

/// The causes, the most common one first.
pub(crate) fn grouped(items: impl IntoIterator<Item = (&'static str, Place)>) -> Vec<Note> {
    let each_counts = items.into_iter().enumerate();
    by_cause(each_counts.map(|(n, (cause, place))| (cause, Some(n), place)))
        .into_iter()
        .map(|(cause, count, places)| Note {
            cause,
            count,
            places,
        })
        .collect()
}

/// What each cause holds back, and where: the cause that hides most first, then by cause. An item
/// is a cause, what it holds back (counted once for each cause) and a place, which is kept once.
pub(crate) fn by_cause<C: Ord, W: Ord, P: PartialEq>(
    items: impl IntoIterator<Item = (C, Option<W>, P)>,
) -> Vec<(C, usize, Vec<P>)> {
    let mut found: BTreeMap<C, (BTreeSet<W>, Vec<P>)> = BTreeMap::new();
    for (cause, held_back, place) in items {
        let (all, places) = found
            .entry(cause)
            .or_insert_with(|| (BTreeSet::new(), Vec::new()));
        all.extend(held_back);
        if !places.contains(&place) {
            places.push(place);
        }
    }
    let counted = found.into_iter().map(|(c, (all, at))| (c, all.len(), at));
    let mut counted: Vec<_> = counted.collect();
    counted.sort_by_key(|(_, count, _)| Reverse(*count));
    counted
}
