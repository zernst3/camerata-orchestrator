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
mod said;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use self::form::{Hides, NotCounted, StoredEnds};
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
        // The code inside a page was read.
        let rest = ecma::beside_code(path, source);
        let source = rest.as_ref().unwrap_or(source);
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

/// Say that a file of the repository was not read as code. Without its text it may use any key.
/// With it only the keys are open whose name stands in it, or a part it may be put together from.
pub fn add_unread(ends: &mut StoredEnds, path: &str, reason: &str, text: Option<&str>) {
    if let Some(text) = text {
        for end in count::loose(ends) {
            crate::ends_stop::look_now();
            let at = quoted(text, &end.key, |_| false).or_else(|| built(text, &end.key));
            if let Some(line) = at {
                let place = Place {
                    file: path.to_string(),
                    line,
                    end_line: line,
                };
                ends.mentions.entry(end.key).or_insert(place);
            }
        }
    }
    ends.not_counted.push(NotCounted {
        place: Place::top(path),
        reason: reason.to_string(),
        hides: match text {
            Some(_) => Hides::Nothing,
            None => Hides::of_missing(path),
        },
    });
}

/// The first line where `key` may be put together: `"cart:" + id`, `${name}:cart`.
fn built(text: &str, key: &str) -> Option<u32> {
    let line = |at: usize| {
        let before = text[..at].bytes().filter(|byte| *byte == b'\n').count();
        u32::try_from(before + 1).unwrap_or(u32::MAX)
    };
    let is_quote = |sign: char| "\"'`".contains(sign);
    let (start, end) = (key.split("{}").next()?, key.rsplit("{}").next()?);
    // Two signs say little, and they are what a search needs.
    let first: String = start.chars().take(2).collect();
    let last: String = end
        .chars()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let starts = text.match_indices(first.as_str()).find(|(at, _)| {
        let same = text[*at..].char_indices().zip(start.chars());
        let same = same.take_while(|((_, one), other)| one == other).last();
        let Some(((offset, sign), _)) = same else {
            return false;
        };
        let after = &text[at + offset + sign.len_utf8()..];
        let is_joined = after.starts_with("${")
            || after.strip_prefix(is_quote).is_some_and(|after| {
                after.trim_start().starts_with('+') || after.starts_with(".concat(")
            });
        first.chars().count() == 2 && text[..*at].ends_with(is_quote) && is_joined
    });
    let ends = text.match_indices(last.as_str()).find(|(at, _)| {
        let to = at + last.len();
        let same = text[..to].chars().rev().zip(end.chars().rev());
        let length: usize = same
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let before = &text[..to - length];
        let is_joined = before.ends_with('}')
            || before.strip_suffix(is_quote).is_some_and(|before| {
                before.trim_end().ends_with('+') || before.ends_with(".concat(")
            });
        last.chars().count() == 2 && text[to..].starts_with(is_quote) && is_joined
    });
    starts.or(ends).map(|(at, _)| line(at))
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
