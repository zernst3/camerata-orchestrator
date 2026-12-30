//! Two names that differ in a letter of a short word, when the repository has both words: `SHOP_ENV`
//! and `SHOP_VENV`. Nobody can tell whether that is a slip. A longer word that stands twice may have
//! the same mistake twice, and so shows nothing.

use std::collections::BTreeSet;

use super::form::{Ends, Kind, Near, SettingName};
use super::names::near;
use super::odd_words::is_word;

/// Letters of the shorter one of two words that may both be meant.
const SHORT: usize = 4;

/// The two words that differ, in small letters, when nothing else does and one is short.
fn words(one: &str, other: &str) -> Option<[String; 2]> {
    if one.matches('_').count() != other.matches('_').count() {
        return None;
    }
    let mut differ = one.split('_').zip(other.split('_')).filter(|(a, b)| a != b);
    let (Some((a, b)), None) = (differ.next(), differ.next()) else {
        return None;
    };
    (a.len().min(b.len()) <= SHORT).then(|| [a, b].map(str::to_ascii_lowercase))
}

/// A name that the code reads and one that a file sets, with the words that no file had yet.
struct Pair<'e> {
    names: [&'e SettingName; 2],
    missing: Vec<(usize, String)>,
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let read: BTreeSet<&SettingName> = ends.reads.iter().map(|r| &r.name).collect();
    let set = ends.sets.iter().filter(|s| s.kind != Kind::Code);
    let set: BTreeSet<&SettingName> = set.map(|s| &s.name).collect();
    let mut open: Vec<Pair<'_>> = Vec::new();
    for one in &read {
        for other in set.iter().filter(|other| *other != one) {
            crate::ends_stop::look();
            let (a, b) = (one.as_str(), other.as_str());
            if a.len().abs_diff(b.len()) > 1 {
                continue;
            }
            if let Some(words) = words(a, b).filter(|_| near(a, b) == Some(Near::Slip)) {
                open.push(Pair {
                    names: [*one, *other],
                    missing: words.into_iter().enumerate().collect(),
                });
            }
        }
    }
    if open.is_empty() {
        return;
    }
    for (_, text) in files {
        crate::ends_stop::look_now();
        let small = text.to_ascii_lowercase();
        for Pair { names, missing } in &mut open {
            missing.retain(|(i, word)| {
                let whole = names[*i].as_str().to_ascii_lowercase();
                let mut all = small.match_indices(word.as_str());
                !all.any(|(at, _)| is_word(text, &small, at, word, &whole))
            });
        }
    }
    let both = open.iter().filter(|pair| pair.missing.is_empty());
    let both = both.map(|pair| (pair.names[0].clone(), pair.names[1].clone()));
    ends.two_words = both.collect();
}
