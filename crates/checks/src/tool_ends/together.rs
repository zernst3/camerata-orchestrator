//! Two names that stand side by side, as in a list of old and new names: `{"port": "harbour"}`,
//! `("port", "harbour")`, `port: harbour`. Such a list may stand in any file, also in a data file.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::form::ToolEnds;
use super::renames::rules::DATA;
use super::written::{in_question, is_code, known_places, places_of, Lines};
use crate::client_server::syntax::in_parallel;
use crate::client_server::Place;
use crate::tool_ends::is_left_out;

/// Signs between two names of one entry, `{"from": "port", "to": "harbour"}` at most.
const MAX_BETWEEN: usize = 24;
/// Words between them that say what each one is.
const OF_ENTRIES: &[&str] = &[
    "from", "to", "old", "new", "name", "newName", "new_name", "source", "target", "value", "key",
];

/// Two names, and the first place where they stand together.
pub(super) type Together = BTreeMap<(String, String), Place>;

/// Look for pairs of the names on which the two ends of a tool differ. `steps`: the files with the
/// steps that rename.
pub(super) fn find(files: &[(String, String)], steps: &[&str], ends: &ToolEnds) -> Together {
    let names = in_question(ends);
    let is_read = |path: &str| {
        !is_left_out(path) && (is_code(path) || DATA.iter().any(|end| path.ends_with(end)))
    };
    let read: Vec<_> = files.iter().filter(|(path, _)| is_read(path)).collect();
    let read = known_to(steps, &read);
    let all = in_parallel(&read, |(path, source)| {
        let lines = Lines::new(source);
        let mut places: Vec<(usize, &str)> = places_of(source, &names).collect();
        places.sort_unstable();
        let mut found = Vec::new();
        for pair in places.windows(2) {
            let ((first, one), (second, other)) = (pair[0], pair[1]);
            let end = first + one.len();
            let is_near = one != other && second >= end && second - end <= MAX_BETWEEN;
            // The ends themselves: `tides(port=args["harbour"])`.
            let line = lines.of(first);
            let is_known = |name| {
                let mut known = known_places(ends, path, name).into_iter();
                known.any(|place| (place.line..=place.end_line).contains(&line))
            };
            // `port,harbour` in a file of such lines.
            let is_row = || {
                let is_table = [".csv", ".tsv", ".txt"]
                    .iter()
                    .any(|end| path.ends_with(end));
                is_table && !source[end..second].contains('\n')
            };
            let is_entry = is_entry(source, (first, one), (second, other), is_code(path));
            if is_near && (is_entry || is_row()) && !is_known(one) && !is_known(other) {
                let place = Place {
                    file: path.clone(),
                    line,
                    end_line: line,
                };
                found.push(((one.to_string(), other.to_string()), place));
            }
        }
        found
    });
    let mut together = Together::new();
    for (pair, place) in all.into_iter().flatten() {
        together.entry(pair).or_insert(place);
    }
    for one in &names {
        for other in &names {
            let part = other
                .strip_prefix(one.as_str())
                .or_else(|| other.strip_suffix(one.as_str()));
            let Some(part) = part.filter(|part| !part.is_empty()) else {
                continue;
            };
            // `key.removesuffix("_id")` makes the one of the other.
            let is_said = |source: &&str| {
                ['"', '\'']
                    .iter()
                    .any(|quote| source.contains(&format!("{quote}{part}{quote}")))
            };
            if steps.iter().any(is_said) {
                let place = ends.renamed.first().or(ends.names_looked_up.first());
                let place = place.map_or_else(|| Place::top(""), |step| step.place.clone());
                together.insert((one.clone(), other.clone()), place);
            }
        }
    }
    together
}

/// Those of `files` that a step can take its list from: they are named in its file, or in one that is
/// named there. The files of the steps are among them.
fn known_to<'a>(steps: &[&str], files: &[&'a (String, String)]) -> Vec<&'a (String, String)> {
    let mut known: BTreeSet<&str> = BTreeSet::new();
    let mut from: Vec<&str> = steps.to_vec();
    for _ in 0..2 {
        let is_part = |c: char| c.is_alphanumeric() || "_-".contains(c);
        let words: HashSet<&str> = from.iter().flat_map(|s| s.split(|c| !is_part(c))).collect();
        let is_named = |path: &str| {
            let name = path.rsplit('/').next().unwrap_or(path);
            words.contains(name.split('.').next().unwrap_or(name))
        };
        let more: Vec<_> = files
            .iter()
            .filter(|(path, _)| is_named(path) && !known.contains(path.as_str()))
            .collect();
        from = more.iter().map(|(_, source)| source.as_str()).collect();
        known.extend(more.iter().map(|(path, _)| path.as_str()));
    }
    let is_step = |source: &str| steps.iter().any(|step| std::ptr::eq(*step, source));
    let all = files.iter().copied();
    all.filter(|(path, source)| known.contains(path.as_str()) || is_step(source))
        .collect()
}

/// Whether two names make one entry of a list of names: a key with its value, or a pair. Three names
/// in a row are a list of another kind.
fn is_entry(source: &str, first: (usize, &str), second: (usize, &str), is_code: bool) -> bool {
    let end = first.0 + first.1.len();
    if second.0 < end || second.0 - end > MAX_BETWEEN {
        return false;
    }
    let is_quote = |c: char| matches!(c, '"' | '\'');
    let after = &source[second.0 + second.1.len()..];
    let is_text = source[..second.0].ends_with(is_quote) && after.starts_with(is_quote);
    if is_code && !is_text {
        return false;
    }
    let between = &source[end..second.0];
    // `message text` is prose.
    if !between.contains([':', ',', '=']) {
        return false;
    }
    let words = between.split(|c: char| !(c.is_alphanumeric() || c == '_'));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let is_key = between
        .trim_start_matches(is_quote)
        .trim_start()
        .starts_with(':');
    let before = source[..first.0].trim_end_matches(is_quote).trim_end();
    let after = after.trim_start_matches(is_quote).trim_start();
    // `("port", "harbour")`. `{"type": "port", "harbour": 1}` is a value and the next key.
    let is_pair = || before.ends_with(['(', '[']) && after.starts_with([')', ']']);
    (is_key || !words.is_empty() || is_pair()) && words.iter().all(|word| OF_ENTRIES.contains(word))
}
