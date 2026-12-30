//! A name that a program gets in one line of the repository and that stands nowhere else, while another
//! name that is nearly the same is known: `POSGRES_USER` for a database, `LOG_LEVL` beside `LOG_LEVEL`
//! in other files. Whoever reads it, the right name shows that this one may be a mistake.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Ends, Near, SettingName};
use super::may_read::is_of_the_system;
use super::names::{is_other_order, near};
use crate::client_server::Place;

/// The settings of images that many projects start.
const OF_IMAGES: &str = include_str!("image_names.txt");

/// The shortest name that is looked at. Two short ones are near by chance.
const SHORTEST: usize = 6;

fn known() -> impl Iterator<Item = &'static str> {
    let rows = OF_IMAGES.lines().chain(super::may_read::of_the_system());
    rows.filter(|row| !row.starts_with('#'))
}

/// The names in capitals with a `_` in a text, each with its line, from one.
pub(super) fn names_in(text: &str) -> impl Iterator<Item = (&str, u32)> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let lines = (1u32..).zip(text.lines());
    lines
        .filter(|(_, line)| line.contains('_'))
        .flat_map(move |(at, line)| {
            let words = line.split(move |c: char| !is_part(c));
            let words = words.filter(|w| w.len() >= SHORTEST && w.contains('_'));
            let words = words.filter(|w| !w.bytes().any(|b| b.is_ascii_lowercase()));
            words.map(move |word| (word, at))
        })
}

/// Whether both have the same mistake-prone form: nearly all letters, or all words in another order.
fn is_nearly(name: &str, right: &str) -> bool {
    let is_close = name.len().abs_diff(right.len()) <= 1;
    is_close && (is_other_order(name, right) || near(name, right) == Some(Near::Slip))
}

/// Whether a setting of a well known image has a word more: `MONGO_ROOT_PASSWORD`.
fn is_cut(name: &str, right: &str) -> bool {
    name.len() < right.len()
        && near(name, right) == Some(Near::Similar)
        && name.split('_').next() == right.split('_').next()
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let used =
        |name: &SettingName| ends.used.contains(name) || ends.reads.iter().any(|r| r.name == *name);
    let known: BTreeSet<&str> = known().collect();
    // Each name with its places, and the names that stand beside it.
    let mut open: BTreeMap<&str, (Vec<&Place>, BTreeSet<&str>)> = BTreeMap::new();
    for block in &ends.started {
        for (name, place) in block {
            let text = name.as_str();
            if text.len() < SHORTEST || known.contains(text) || is_of_the_system(text) || used(name)
            {
                continue;
            }
            let (places, beside) = open.entry(text).or_default();
            if !places.contains(&place) {
                places.push(place);
            }
            beside.extend(block.iter().map(|(name, _)| name.as_str()));
        }
    }
    open.retain(|_, (places, _)| places.len() == 1);
    if open.is_empty() {
        return;
    }
    let mut others: BTreeSet<&str> = known.clone();
    for (path, text) in files {
        crate::ends_stop::look_now();
        for (word, line) in names_in(text) {
            let own = open.get(word).and_then(|(places, _)| places.first());
            match own {
                Some(place) if place.file == *path && place.line == line => {}
                // It stands in a second line, so somebody means it.
                Some(_) => {
                    open.remove(word);
                    others.insert(word);
                }
                None => {
                    others.insert(word);
                }
            }
        }
    }
    others.extend(open.keys());
    let mut found = Vec::new();
    for (name, (places, beside)) in open {
        let place = places[0];
        let is_of_an_image = ends.of_others.contains(&(place.file.clone(), place.line));
        let mut right = others.iter().filter(|o| !beside.contains(*o));
        let is_odd = right.any(|right| {
            crate::ends_stop::look();
            is_nearly(name, right)
                || (is_of_an_image && known.contains(right) && is_cut(name, right))
        });
        if let Some(name) = SettingName::read(name).filter(|_| is_odd) {
            found.push((name, place.clone()));
        }
    }
    ends.odd_starts = found;
}
