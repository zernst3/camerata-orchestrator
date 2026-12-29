//! Cookies and browser storage (#1808): which keys the code writes, reads and removes, and what
//! stands inside a value, held against each other.
//!
//! Read from the code alone: no model, no network, no clock. Behind
//! `CAMERATA_FEATURE_COUNT_STORED_DATA`, off by default, an inspection hands the operator
//! [`compare::Compared::lines`].
//!
//! The design is `docs/design/three-comparisons.md`, section 14.
//!
//! - [`form`]: what a reader fills in.
//! - [`ecma`], [`python`]: the readers.
//! - [`count`]: the keys and those with one end.
//! - [`near`]: how alike two keys are.
//! - [`compare`]: what does not fit, and the lines.

pub mod compare;
pub mod count;
mod ecma;
pub mod form;
mod near;
mod packages;
mod python;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use self::form::{Hides, StoredEnds};
use crate::arch_checker::RepoView;
use crate::client_server::syntax::is_ecma;
use crate::client_server::Place;
use crate::model_calls::skipped;

/// Files that hold no code. A page (`.html`) does.
const NO_CODE: &[&str] = &[
    "md", "mdx", "txt", "rst", "css", "scss", "svg", "csv", "lock", "map", "snap", "log", "json",
    "yml", "yaml", "toml", "po",
];

/// Read the cookies and the browser storage of a repository. Test code and vendored or built code
/// are not the product's own and are left out.
pub fn stored_ends(repo: &RepoView<'_>) -> StoredEnds {
    let mut ends = ecma::read(repo.files);
    ends.add(python::read(repo.files));
    let keys = with_one_end(&ends);
    for (path, source) in repo.files {
        let ending = path.rsplit('.').next().unwrap_or_default();
        let is_damaged = ends
            .not_counted
            .iter()
            .any(|n| n.hides == Hides::File && n.place.file == *path);
        // Whole files in JavaScript and TypeScript were looked at by the reader.
        if skipped(path) || NO_CODE.contains(&ending) || (is_ecma(path) && !is_damaged) {
            continue;
        }
        for (key, known) in &keys {
            crate::ends_stop::look_now();
            if let Some(line) = quoted(source, key, |line| known.contains(&(path.clone(), line))) {
                let place = Place {
                    file: path.clone(),
                    line,
                    end_line: line,
                };
                ends.mentions.entry(key.clone()).or_insert(place);
            }
        }
    }
    ends
}

/// The keys that are written and not read, or read or removed and not written, with the lines
/// that are known to hold them.
fn with_one_end(ends: &StoredEnds) -> BTreeMap<String, BTreeSet<(String, u32)>> {
    let loose = count::loose(ends);
    let mut keys: BTreeMap<String, BTreeSet<(String, u32)>> = BTreeMap::new();
    for end in loose {
        if !end.key.contains("{}") {
            keys.entry(end.key).or_default();
        }
    }
    for one in &ends.uses {
        if let Some(known) = keys.get_mut(&one.key) {
            let lines = one.named.iter().flat_map(|place| {
                let lines = place.line..=place.end_line.min(place.line + 3);
                lines.map(|line| (place.file.clone(), line))
            });
            known.extend(lines);
        }
    }
    keys
}

/// The first line where `key` stands as a whole text of the code, and that is not known.
fn quoted(source: &str, key: &str, is_known: impl Fn(u32) -> bool) -> Option<u32> {
    let is_text = |at: usize| {
        let before = source[..at].chars().next_back();
        let after = source[at + key.len()..].chars().next();
        before == after && before.is_some_and(|c| "\"'`".contains(c))
    };
    source
        .match_indices(key)
        .filter(|(at, _)| is_text(*at))
        .map(|(at, _)| {
            let before = source[..at].bytes().filter(|b| *b == b'\n').count();
            u32::try_from(before + 1).unwrap_or(u32::MAX)
        })
        .find(|line| !is_known(*line))
}
