//! A setting that the code asks for in one file only, that no other file has, and that is nearly
//! another setting of the app. The code can do without it, so nobody notices: `SHOP_MAIN_PORT` in one
//! file, when the example and all other code have `SHOP_PORT`. The same words in another form,
//! `SHOPPORT`, may stand in more files, as long as all of them are code of the app.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Ends, Kind, Near, SettingName};
use super::mentions::is_for_a_try;
use super::names::{is_other_order, near};
use super::odd_starts::names_in;

/// Endings of files with code.
const CODE: [&str; 8] = [".py", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts"];

/// A name with those that are nearly the same and stand in other files.
struct Lone<'e> {
    /// The files that ask for it.
    files: BTreeSet<&'e str>,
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
        ['"', '\''].into_iter().any(is_quoted) || is_member
    })
}

/// Whether a file holds code, and none for a test or an example.
pub(super) fn is_code_of_the_app(path: &str) -> bool {
    CODE.iter().any(|end| path.ends_with(end)) && !is_for_a_try(path)
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let mut places: BTreeMap<&SettingName, BTreeSet<&str>> = BTreeMap::new();
    for read in &ends.reads {
        let files = places.entry(&read.name).or_default();
        files.insert(&read.place.file);
    }
    // Code that sets the name it asks for has the same mistake in both places.
    let in_files = ends.sets.iter().filter(|s| s.kind != Kind::Code);
    let set: BTreeSet<&SettingName> = in_files.map(|s| &s.name).collect();
    let by_code = ends.sets.iter().filter(|s| s.kind == Kind::Code);
    let mut set_in: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for set in by_code {
        let files = set_in.entry(set.name.as_str()).or_default();
        files.insert(set.place.file.as_str());
    }
    let all: BTreeSet<&SettingName> = places.keys().chain(&set).copied().collect();
    let mut lone: BTreeMap<&str, Lone<'_>> = BTreeMap::new();
    for (name, files) in &places {
        if set.contains(name) {
            continue;
        }
        let near = all.iter().filter(|other| {
            crate::ends_stop::look();
            let (name, other) = (name.as_str(), other.as_str());
            match files.len() {
                1 => is_nearly(name, other),
                _ if set_in.contains_key(name) => is_nearly(name, other),
                _ => *name != *other && has_same_words(name, other),
            }
        });
        let others: BTreeSet<&str> = near.map(|other| other.as_str()).collect();
        if !others.is_empty() {
            let files = files.clone();
            lone.insert(name.as_str(), Lone { files, others });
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
        let is_code = is_code_of_the_app(path);
        lone.retain(|name, lone| {
            let is_asking = lone.files.contains(path.as_str());
            match (here.contains(name), is_asking) {
                (false, false) => return true,
                // The field of a class has another form of the name, which no text shows.
                (false, true) => return false,
                (true, false) if !is_code => return false,
                (true, false)
                    if set_in
                        .get(name)
                        .is_some_and(|all| all.contains(path.as_str())) => {}
                (true, false) => lone.others.retain(|other| has_same_words(name, other)),
                (true, true) => {}
            }
            // A sentence with the right name, "set SHOP_PORT", is on the side of that one.
            lone.others
                .retain(|other| !here.contains(other) || !is_asked(text, other));
            !lone.others.is_empty()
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

/// The one setting that `name` surely means: only code asks for `name`, other files have the
/// same words in another form, and no third name comes near. A wrong letter is judged by its word.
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
