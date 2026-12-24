//! What a comparison of two ends could not say, for the person who reads the result: one line for
//! each cause with its number and its places, never one line for each name.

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
    let mut found: Vec<Note> = Vec::new();
    for (cause, place) in items {
        let at = found.iter().position(|n| n.cause == cause);
        let at = at.unwrap_or_else(|| {
            found.push(Note {
                cause,
                count: 0,
                places: Vec::new(),
            });
            found.len() - 1
        });
        let note = &mut found[at];
        note.count += 1;
        if !note.places.contains(&place) {
            note.places.push(place);
        }
    }
    found.sort_by(|a, b| (b.count, a.cause).cmp(&(a.count, b.cause)));
    found
}
