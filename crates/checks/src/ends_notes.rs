//! What a comparison of two ends could not say, for the person who reads the result: one line for
//! each cause with its number and its places, never one line for each name.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::client_server::Place;
use crate::ends_shared::spot;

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
    pairs(
        items
            .into_iter()
            .map(|(cause, place)| (cause, place, Vec::new())),
    )
}

/// The same for doubts about more than one place: all are named, and the group counts once.
pub(crate) fn pairs(
    items: impl IntoIterator<Item = (&'static str, Place, Vec<Place>)>,
) -> Vec<Note> {
    let each_counts = items.into_iter().enumerate();
    let places = each_counts.flat_map(|(n, (cause, one, others))| {
        let places = std::iter::once(one).chain(others);
        places.map(move |place| (cause, Some(n), place))
    });
    by_cause(places)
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

/// The most places that one line names. The rest is counted.
const MOST_PLACES: usize = 12;

/// Places in one line: `src/a.ts:3, src/b.ts:9 and 4 more`.
pub(crate) fn listed(places: impl IntoIterator<Item = String>) -> String {
    let mut places: Vec<String> = places.into_iter().collect();
    let more = places.len().saturating_sub(MOST_PLACES);
    places.truncate(MOST_PLACES);
    let named = places.join(", ");
    match more {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

impl Note {
    /// The note as a line for the operator.
    pub(crate) fn line(&self) -> String {
        let places = listed(self.places.iter().map(spot));
        format!(
            "Worth knowing ({}): {}, in {places}.",
            self.count, self.cause
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_a_few_places_and_counts_the_rest() {
        let place = |line| Place {
            file: "src/a.ts".to_string(),
            line,
            end_line: line,
        };
        let all = (1..=14).map(|line| ("nobody can say", place(line)));
        let line = grouped(all)[0].line();
        assert!(line.starts_with("Worth knowing (14): nobody can say, in src/a.ts:1, "));
        assert!(line.ends_with("src/a.ts:12 and 2 more."), "{line}");
        let one = grouped([("nobody can say", place(7))])[0].line();
        assert_eq!(one, "Worth knowing (1): nobody can say, in src/a.ts:7.");
    }

    #[test]
    fn a_cause_counts_what_it_holds_back_once_and_the_biggest_comes_first() {
        let items = [
            ("b", Some("x"), 1),
            ("a", None, 2),
            ("b", Some("x"), 3),
            ("c", Some("x"), 1),
            ("c", Some("y"), 1),
        ];
        assert_eq!(
            by_cause(items),
            [("c", 2, vec![1]), ("b", 1, vec![1, 3]), ("a", 0, vec![2])]
        );
    }
}
