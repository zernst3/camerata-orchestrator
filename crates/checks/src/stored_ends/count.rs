//! The loose ends and their pairs. Nothing here says that something is wrong.

use std::collections::{BTreeMap, HashMap};

use super::form::{Act, NotCounted, Store, StoredEnds};
use crate::client_server::Place;
use crate::ends_shared::spot;

/// The most pairs that are listed. With many loose ends each stands beside each, and nobody reads
/// that. The rest is counted.
const MAX_PAIRS: usize = 1_000;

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
    /// The pairs, the likest first, at most a thousand. The two stores of the browser count as one
    /// here.
    pub pairs: Vec<Pair>,
    /// Pairs that are not in the list.
    pub more_pairs: usize,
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
    // Only a key with a gap can meet one that is written in another way.
    let (with_gap, plain): (Vec<_>, Vec<_>) =
        keys.iter().partition(|((_, key), _)| key.contains("{}"));
    let has = |(store, key): (Store, &str), is: &dyn Fn(&Ends) -> bool| {
        let same = known.get(&(store, key)).map(|at| &keys[*at].1);
        let others = match key.contains("{}") {
            true => &[&with_gap[..], &plain[..]][..],
            false => &[&with_gap[..]][..],
        };
        same.is_some_and(is)
            || others.iter().copied().flatten().any(|((s, k), ends)| {
                crate::ends_stop::look();
                #[cfg(test)]
                crate::ends_shared::steps::add(1);
                *s == store && meets(k, key) && is(ends)
            })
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
    let written: Vec<&LooseEnd> = {
        let loose = found.loose.iter();
        loose.filter(|l| l.side == Side::Written).collect()
    };
    let never_removed: Vec<&LooseEnd> = never_removed.iter().collect();
    let (written, never_removed) = (Written::new(&written), Written::new(&never_removed));
    let others = found.loose.iter().filter(|l| l.side != Side::Written);
    let others: Vec<(&LooseEnd, &Written<'_>)> = others
        .map(|other| match other.side {
            Side::Removed => (other, &never_removed),
            _ => (other, &written),
        })
        .collect();
    let all: usize = others
        .iter()
        .map(|(other, by)| by.beside(other).len())
        .sum();
    // The ones that look alike first, so that none of them is cut before one that does not.
    let alike = others.iter().flat_map(|(other, by)| by.like(other));
    let mut pairs: Vec<Pair> = alike.take(MAX_PAIRS).collect();
    pairs.sort_by_key(|pair| pair.alike);
    let unlike = others.iter().flat_map(|(other, by)| by.unlike(other));
    pairs.extend(unlike.take(MAX_PAIRS - pairs.len()));
    found.more_pairs = all - pairs.len();
    found.pairs = pairs;
    found
}

/// The keys that are written, for finding those that go with another.
struct Written<'a> {
    cookies: Vec<&'a LooseEnd>,
    in_browser: Vec<&'a LooseEnd>,
    /// By the store being a cookie or not, and by the letters of the key alone.
    by_letters: HashMap<(bool, String), Vec<&'a LooseEnd>>,
}

fn is_cookie(end: &LooseEnd) -> bool {
    end.store == Store::Cookie
}

impl<'a> Written<'a> {
    fn new(all: &[&'a LooseEnd]) -> Self {
        let mut by_letters: HashMap<_, Vec<&LooseEnd>> = HashMap::new();
        for end in all {
            let key = (is_cookie(end), letters(&end.key));
            by_letters.entry(key).or_default().push(end);
        }
        let (cookies, in_browser) = all.iter().copied().partition(|end| is_cookie(end));
        Written {
            cookies,
            in_browser,
            by_letters,
        }
    }

    fn beside(&self, other: &LooseEnd) -> &[&'a LooseEnd] {
        match is_cookie(other) {
            true => &self.cookies,
            false => &self.in_browser,
        }
    }

    /// The pairs of `other` with a key that looks like it.
    fn like<'b>(&'b self, other: &'b LooseEnd) -> impl Iterator<Item = Pair> + use<'a, 'b> {
        let key = (is_cookie(other), letters(&other.key));
        let found = self.by_letters.get(&key).into_iter().flatten();
        found.map(|written| Pair::new(written, other))
    }

    /// The pairs of `other` with every other key.
    fn unlike<'b>(&'b self, other: &'b LooseEnd) -> impl Iterator<Item = Pair> + use<'a, 'b> {
        let own = letters(&other.key);
        let found = self.beside(other).iter();
        found
            .filter(move |written| letters(&written.key) != own)
            .map(|written| Pair::new(written, other))
    }
}

impl Pair {
    fn new(written: &LooseEnd, other: &LooseEnd) -> Self {
        crate::ends_stop::look();
        #[cfg(test)]
        crate::ends_shared::steps::add(1);
        Pair {
            alike: alike(&written.key, &other.key),
            written: written.clone(),
            other: other.clone(),
        }
    }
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

/// A key without capitals and without the signs between its words.
fn letters(key: &str) -> String {
    let letters = key.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

fn alike(one: &str, other: &str) -> Alike {
    if one == other {
        Alike::OtherStore
    } else if letters(one) == letters(other) {
        Alike::Spelling
    } else {
        Alike::No
    }
}

impl Count {
    /// The lines for the operator: the numbers, each loose end, each pair, and what may hide more.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.keys > 0 {
            let keys = if self.keys == 1 { "key" } else { "keys" };
            let more = match self.more_pairs {
                0 => String::new(),
                more => format!(" {more} more pairs of loose ends are not listed."),
            };
            lines.push(format!(
                "Stored data: {} {keys}, {} with both ends. What stands inside a value is not looked at.{more}",
                self.keys, self.both_ends
            ));
        }
        for end in &self.loose {
            let store = match end.store {
                Store::Cookie => "a cookie",
                Store::Local => "local storage",
                Store::Session => "session storage",
            };
            let (key, place) = (&end.key, spot(&end.place));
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
                spot(&pair.written.place),
                pair.other.key,
                spot(&pair.other.place)
            ));
        }
        for one in &self.not_counted {
            lines.push(format!(
                "Not counted: {}, in {}.",
                one.reason,
                spot(&one.place)
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn many(size: usize) -> StoredEnds {
        let one = |act, key: String| crate::stored_ends::form::StoredUse {
            store: Store::Local,
            act,
            key,
            place: Place {
                file: "a.ts".to_string(),
                line: 1,
                end_line: 1,
            },
        };
        // The last one that is written is meant by the last one that is read.
        let keys = (0..size).flat_map(|n| {
            let name = if n + 1 == size {
                "last_one".to_string()
            } else {
                format!("w{n}")
            };
            let read = if n + 1 == size {
                "lastOne".to_string()
            } else {
                format!("r{n}")
            };
            [one(Act::Write, name), one(Act::Read, read)]
        });
        StoredEnds {
            uses: keys.collect(),
            ..StoredEnds::default()
        }
    }

    #[test]
    fn many_loose_ends_are_counted_and_not_each_paired_with_each() {
        let found = count(&many(1_500));
        assert_eq!((found.keys, found.loose.len()), (3_000, 3_000));
        assert_eq!(found.pairs.len(), MAX_PAIRS);
        assert_eq!(found.pairs.len() + found.more_pairs, 1_500 * 1_500);
        // The likest is there, however late it comes.
        assert_eq!(found.pairs[0].alike, Alike::Spelling);
        assert_eq!(found.pairs[0].other.key, "lastOne");
        assert!(found.lines()[0].ends_with("2249000 more pairs of loose ends are not listed."));
        let few = count(&many(20));
        assert_eq!((few.pairs.len(), few.more_pairs), (400, 0));
        assert!(few.lines()[0].ends_with("is not looked at."));
        crate::ends_shared::steps::at_most_evenly(1_500, |size| {
            count(&many(size));
        });
    }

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
