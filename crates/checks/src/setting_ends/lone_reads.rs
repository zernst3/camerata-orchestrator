//! A setting that the code asks for in one file only, that no other file has, and that is nearly
//! another setting of the app. The code can do without it, so nobody notices: `SHOP_MAIN_PORT` in one
//! file, when the example and all other code have `SHOP_PORT`.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Ends, Near, SettingName};
use super::names::{is_other_order, near};
use super::odd_starts::names_in;

/// A name of one file with those that are nearly the same and stand in other files.
struct Lone<'e> {
    file: &'e str,
    others: BTreeSet<&'e str>,
}

/// Whether nobody means two names: they differ in a letter or in the order of their words.
fn is_one(name: &str, other: &str) -> bool {
    near(name, other) == Some(Near::Slip) || is_other_order(name, other)
}

/// Whether two names may well be one: a letter, the order, or a word behind the first.
fn is_nearly(name: &str, other: &str) -> bool {
    let first = |name: &str| name.split('_').next().map(str::to_string);
    let is_similar = near(name, other) == Some(Near::Similar) && first(name) == first(other);
    is_similar || is_one(name, other)
}

/// Whether a text has `name` as a word of the code, and not only in a sentence: `"SHOP_PORT"`,
/// `env.SHOP_PORT`.
fn is_asked(text: &str, name: &str) -> bool {
    let mut all = text.match_indices(name);
    all.any(|(at, _)| {
        let (before, after) = (&text[..at], &text[at + name.len()..]);
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let is_quoted = |sign: char| before.ends_with(sign) && after.starts_with(sign);
        let is_member = before.ends_with('.') && !after.starts_with(is_part);
        ['"', '\'', '`'].into_iter().any(is_quoted) || is_member
    })
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let mut places: BTreeMap<&SettingName, BTreeSet<&str>> = BTreeMap::new();
    for read in &ends.reads {
        let files = places.entry(&read.name).or_default();
        files.insert(&read.place.file);
    }
    let set: BTreeSet<&SettingName> = ends.sets.iter().map(|s| &s.name).collect();
    let all: BTreeSet<&SettingName> = places.keys().chain(&set).copied().collect();
    let mut lone: BTreeMap<&str, Lone<'_>> = BTreeMap::new();
    for (name, files) in &places {
        let Some(file) = files.first().filter(|_| files.len() == 1) else {
            continue;
        };
        if set.contains(name) {
            continue;
        }
        let near = all.iter().filter(|other| {
            crate::ends_stop::look();
            is_nearly(name.as_str(), other.as_str())
        });
        let others: BTreeSet<&str> = near.map(|other| other.as_str()).collect();
        if !others.is_empty() {
            lone.insert(name.as_str(), Lone { file, others });
        }
    }
    // Somebody means a name that a second file has, and two names that one file has.
    let mut files_with: BTreeMap<&str, usize> = BTreeMap::new();
    let wanted: BTreeSet<&str> = lone
        .values()
        .flat_map(|l| l.others.iter().copied())
        .collect();
    for (path, text) in files {
        if lone.is_empty() {
            return;
        }
        crate::ends_stop::look_now();
        let here: BTreeSet<&str> = names_in(text).map(|(name, _)| name).collect();
        for name in wanted.intersection(&here) {
            *files_with.entry(*name).or_default() += 1;
        }
        lone.retain(|name, lone| match lone.file == path {
            // The field of a class has another form of the name, which no text shows.
            true => {
                // A sentence with the right name, "set SHOP_PORT", is on the side of that one.
                lone.others.retain(|other| {
                    !here.contains(other) || (is_one(name, other) && !is_asked(text, other))
                });
                here.contains(name) && !lone.others.is_empty()
            }
            false => !here.contains(name),
        });
    }
    // Of two names with a file each nobody can say which one is wrong.
    let is_known = |other: &&&str| files_with.get(**other).is_some_and(|n| *n >= 2);
    let pairs = lone.iter().flat_map(|(name, lone)| {
        let others = lone.others.iter().filter(is_known);
        others.filter_map(|other| Some((SettingName::read(name)?, SettingName::read(other)?)))
    });
    ends.lone = pairs.collect();
}

/// Whether two names have the same words, in another order or parted in another way.
fn has_same_words(name: &str, other: &str) -> bool {
    is_other_order(name, other) || name.replace('_', "") == other.replace('_', "")
}

/// The one setting that `name` surely means: only one file has `name`, others have the same words in
/// another form, and no third name comes near. A wrong letter is judged by its word.
pub(super) fn meant<'e>(ends: &'e Ends, name: &SettingName) -> Option<&'e SettingName> {
    let near = |pair: &&(SettingName, SettingName)| is_one(pair.0.as_str(), pair.1.as_str());
    let mut own = ends.lone.iter().filter(near).filter(|(n, _)| n == name);
    let (Some((_, right)), None) = (own.next(), own.next()) else {
        return None;
    };
    let others = ends.lone.iter().filter(near);
    let is_only = others.filter(|(_, other)| other == right).count() == 1;
    (is_only && has_same_words(name.as_str(), right.as_str())).then_some(right)
}
