//! The loose ends and their pairs. Nothing here says that something is wrong.

use std::collections::BTreeMap;

use super::form::{Act, NotCounted, Store, StoredEnds};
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

/// How alike the two keys of a pair are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alike {
    /// One key, in the two stores of the browser.
    OtherStore,
    /// They differ only in capitals and in the signs between the words.
    Spelling,
    No,
}

/// A key that is written beside one that is read or removed, each without its other end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub alike: Alike,
    pub written: LooseEnd,
    pub other: LooseEnd,
}

/// The count.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Count {
    /// Keys, each store by itself.
    pub keys: usize,
    /// Keys that the code writes and reads.
    pub both_ends: usize,
    pub loose: Vec<LooseEnd>,
    /// Every pair, the likest first. The two stores of the browser count as one here.
    pub pairs: Vec<Pair>,
    pub not_counted: Vec<NotCounted>,
}

/// The first place of each thing that is done with one key.
#[derive(Default)]
struct Ends {
    written: Option<Place>,
    read: Option<Place>,
    removed: Option<Place>,
}

/// Count the keys, the loose ends and the pairs.
pub fn count(ends: &StoredEnds) -> Count {
    let mut keys: Vec<((Store, &str), Ends)> = Vec::new();
    let mut known: BTreeMap<(Store, &str), usize> = BTreeMap::new();
    for one in &ends.uses {
        let key = (one.store, one.key.as_str());
        let index = *known.entry(key).or_insert_with(|| {
            keys.push((key, Ends::default()));
            keys.len() - 1
        });
        let found = &mut keys[index].1;
        let place = match one.act {
            Act::Write => &mut found.written,
            Act::Read => &mut found.read,
            Act::Remove => &mut found.removed,
        };
        place.get_or_insert_with(|| one.place.clone());
    }
    let has = |(store, key): (Store, &str), is: &dyn Fn(&Ends) -> bool| {
        keys.iter()
            .any(|((s, k), ends)| *s == store && meets(k, key) && is(ends))
    };
    let mut found = Count {
        keys: keys.len(),
        not_counted: ends.not_counted.clone(),
        ..Count::default()
    };
    // Keys that are written and that nobody removes: the other end of a wrong key in a removal.
    let mut never_removed = Vec::new();
    for (key, ends) in &keys {
        let loose = |side, place: &Place| LooseEnd {
            store: key.0,
            key: key.1.to_string(),
            side,
            place: place.clone(),
        };
        let is_written = has(*key, &|ends| ends.written.is_some());
        let is_read = has(*key, &|ends| ends.read.is_some());
        found.both_ends += usize::from(is_written && is_read);
        if let Some(place) = &ends.written {
            if !is_read {
                found.loose.push(loose(Side::Written, place));
            }
            if !has(*key, &|ends| ends.removed.is_some()) {
                never_removed.push(loose(Side::Written, place));
            }
        } else if !is_written {
            let read = ends.read.iter().map(|place| (Side::Read, place));
            let removed = ends.removed.iter().map(|place| (Side::Removed, place));
            // One that is read as well is named once.
            let first = read.chain(removed).next();
            found
                .loose
                .extend(first.map(|(side, place)| loose(side, place)));
        }
    }
    for other in found.loose.iter().filter(|l| l.side != Side::Written) {
        let written: Vec<&LooseEnd> = match other.side {
            Side::Removed => never_removed.iter().collect(),
            _ => {
                let written = found.loose.iter();
                written.filter(|l| l.side == Side::Written).collect()
            }
        };
        let is_cookie = |end: &LooseEnd| end.store == Store::Cookie;
        for written in written {
            if is_cookie(written) == is_cookie(other) {
                found.pairs.push(Pair {
                    alike: alike(&written.key, &other.key),
                    written: written.clone(),
                    other: other.clone(),
                });
            }
        }
    }
    found.pairs.sort_by_key(|pair| pair.alike);
    found
}

/// Whether two keys may be the same one: equal, or one is a text that the other can become.
fn meets(one: &str, other: &str) -> bool {
    one == other
        || (!other.contains("{}") && becomes(one, other))
        || (!one.contains("{}") && becomes(other, one))
}

/// Whether `text` is what `key` becomes once something stands in each `{}`.
fn becomes(key: &str, text: &str) -> bool {
    let mut parts = key.split("{}");
    let Some(mut left) = parts.next().and_then(|first| text.strip_prefix(first)) else {
        return false;
    };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return left.is_empty();
    }
    while let Some(part) = parts.next() {
        // At least one sign stands in the gap.
        let mut from = left.char_indices().skip(1).map(|(at, _)| at);
        if parts.peek().is_none() {
            return left.len() > part.len() && left.ends_with(part);
        }
        let Some(at) = from.find(|at| left[*at..].starts_with(part)) else {
            return false;
        };
        left = &left[at + part.len()..];
    }
    true
}

fn alike(one: &str, other: &str) -> Alike {
    let bare = |key: &str| -> String {
        let signs = key.chars().filter(|c| c.is_alphanumeric());
        signs.flat_map(char::to_lowercase).collect()
    };
    if one == other {
        Alike::OtherStore
    } else if bare(one) == bare(other) {
        Alike::Spelling
    } else {
        Alike::No
    }
}

fn at(place: &Place) -> String {
    format!("{}:{}", place.file, place.line)
}

impl Count {
    /// The lines for the operator: the numbers, each loose end, each pair, and what may hide more.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.keys > 0 {
            let keys = if self.keys == 1 { "key" } else { "keys" };
            lines.push(format!(
                "Stored data: {} {keys}, {} with both ends. What stands inside a value is not looked at.",
                self.keys, self.both_ends
            ));
        }
        for end in &self.loose {
            let store = match end.store {
                Store::Cookie => "a cookie",
                Store::Local => "local storage",
                Store::Session => "session storage",
            };
            let (key, place) = (&end.key, at(&end.place));
            lines.push(match end.side {
                Side::Written => {
                    format!(
                        "`{key}` is written to {store} in {place}, and no file we read reads it."
                    )
                }
                Side::Read => {
                    format!(
                        "`{key}` is read from {store} in {place}, and no file we read writes it."
                    )
                }
                Side::Removed => format!(
                    "`{key}` is removed from {store} in {place}, and no file we read writes it."
                ),
            });
        }
        for pair in &self.pairs {
            let alike = match pair.alike {
                Alike::OtherStore => ", the same key in two stores",
                Alike::Spelling => ", differs only in spelling",
                Alike::No => "",
            };
            let done = match pair.other.side {
                Side::Removed => "removed",
                _ => "read",
            };
            lines.push(format!(
                "Pair{alike}: `{}` written in {}, `{}` {done} in {}.",
                pair.written.key,
                at(&pair.written.place),
                pair.other.key,
                at(&pair.other.place)
            ));
        }
        for one in &self.not_counted {
            lines.push(format!(
                "Not counted: {}, in {}.",
                one.reason,
                at(&one.place)
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_with_a_gap_meets_what_it_can_become() {
        for (key, text) in [
            ("cart:{}", "cart:1"),
            ("{}:cart", "a:cart"),
            ("a{}b{}c", "a1b2c"),
            ("a{}b{}c", "a1b1b2c"),
            ("a", "a"),
        ] {
            assert!(meets(key, text) && meets(text, key), "{key} {text}");
        }
        for (key, text) in [
            ("cart:{}", "cart:"),
            ("cart:{}", "{}:cart"),
            ("{}b", "b"),
            ("a{}b{}c", "ab2c"),
            ("a", "ab"),
            ("é{}", "ü1"),
        ] {
            assert!(!meets(key, text) && !meets(text, key), "{key} {text}");
        }
    }
}
