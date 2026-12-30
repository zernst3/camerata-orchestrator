//! Where the name of a described tool stands in code that no reader recognises.
//!
//! Before a tool counts as run by nothing, its name is looked for in every file of the product, in
//! any language, as a text of its own (`"get_order"`) or as a key (`get_order:`, or `get_order=`
//! in a call). Code that runs the tool in a way nobody thought of has to write the name there. A
//! name inside a longer text is one people or a model read, and runs nothing.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{NotRead, RunBy, ToolEnds};
use super::words::may_handle_calls;
use crate::client_server::Place;
use crate::tool_ends::is_left_out;

/// Files that hold no code and no settings.
const NO_CODE: &[&str] = &[
    "md", "mdx", "txt", "rst", "html", "css", "scss", "svg", "csv", "lock", "map", "snap", "log",
];

/// Fill [`ToolEnds::mentions`], and name the files that handle tool calls and that no reader
/// takes (`is_read` says which are).
pub(super) fn find(
    files: &[(String, String)],
    is_read: impl Fn(&str) -> bool,
    ends: &mut ToolEnds,
) {
    let names: BTreeSet<&str> = ends
        .described
        .iter()
        .filter(|tool| matches!(tool.by, RunBy::Code | RunBy::CodeForProvider))
        .map(|tool| tool.name.as_str())
        .collect();
    if names.is_empty() {
        return;
    }
    let mut found: BTreeMap<String, Vec<Place>> = BTreeMap::new();
    let mut unread = Vec::new();
    for (path, source) in files {
        let ending = path.rsplit('.').next().unwrap_or_default();
        if is_left_out(path) || NO_CODE.contains(&ending) {
            continue;
        }
        if !is_read(path) && ending != "json" && may_handle_calls(source) {
            unread.push(NotRead {
                place: Place::top(path),
                reason: "a file that handles tool calls, in a language that is not read"
                    .to_string(),
                hides_code: true,
            });
        }
        for name in &names {
            crate::ends_stop::look_now();
            if let Some(line) = mention(ends, path, source, name) {
                let place = Place {
                    file: path.clone(),
                    line,
                    end_line: line,
                };
                found.entry((*name).to_string()).or_default().push(place);
            }
        }
    }
    ends.mentions = found;
    ends.unread.extend(unread);
}

/// The first line where `name` stands as a text or a key outside its own descriptions and the
/// code that is seen to run it.
fn mention(ends: &ToolEnds, path: &str, source: &str, name: &str) -> Option<u32> {
    if !source.contains(name) {
        return None;
    }
    let described = ends.described.iter().filter(|t| t.name == name);
    let runs = ends.dispatches.iter().flat_map(|d| &d.runs);
    let runs = runs.filter(|r| r.name == name);
    let no_use = ends.no_use.iter().filter(|(known, _)| known == name);
    let known: Vec<&Place> = described
        .map(|t| &t.place)
        .chain(runs.map(|r| &r.place))
        .chain(no_use.map(|(_, place)| place))
        .filter(|place| place.file == path)
        .collect();
    let is_known = |line: u32| {
        let mut known = known.iter();
        known.any(|place| (place.line..=place.end_line).contains(&line))
    };
    source
        .match_indices(name)
        .filter(|(at, _)| {
            let end = *at + name.len();
            // In Python `"a" | "b"` is a pattern that runs something.
            is_text_or_key(source, *at, end)
                && (path.ends_with(".py") || !is_type(source, *at, end))
        })
        .map(|(at, _)| {
            let before = source[..at].bytes().filter(|b| *b == b'\n').count();
            u32::try_from(before + 1).unwrap_or(u32::MAX)
        })
        .find(|line| !is_known(*line))
}

fn is_text_or_key(source: &str, start: usize, end: usize) -> bool {
    let before = source[..start].chars().next_back();
    let after = source[end..].chars().next();
    let is_part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "_-$./".contains(c));
    if is_part(before) || is_part(after) {
        return false;
    }
    let is_quoted = matches!((before, after), (Some(b), Some(a)) if b == a && "\"'".contains(b));
    if is_quoted {
        return true;
    }
    let ahead = source[end..].trim_start();
    let behind = source[..start].trim_end().chars().next_back();
    let opens = matches!(behind, Some('{' | ',' | '('));
    opens && (ahead.starts_with(':') || (ahead.starts_with('=') && !ahead.starts_with("==")))
}

/// Whether a quoted name stands in a type: `"get_order" | "refund_order"`, which is no value.
fn is_type(source: &str, start: usize, end: usize) -> bool {
    if start == 0 || !source[..start].ends_with(['"', '\'']) {
        return false;
    }
    let ahead = source[end + 1..].trim_start();
    let behind = source[..start - 1].trim_end();
    (ahead.starts_with('|') && !ahead.starts_with("||"))
        || (behind.ends_with('|') && !behind.ends_with("||"))
}
