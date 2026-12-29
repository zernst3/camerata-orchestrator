//! The types of TypeScript. They say what a value looks like and never run, so a name in them
//! supplies nothing. That is read from the code, never from the name of a file or from a line that
//! says the file is generated.

use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::super::source::Source;

/// Whether one of the ranges holds the byte `at`.
pub(super) fn hold(types: &[Range<usize>], at: usize) -> bool {
    types.iter().any(|range| range.contains(&at))
}

pub(super) fn of(path: &str, text: &str) -> Vec<Range<usize>> {
    if !is_typescript(path) || !(text.contains("interface") || text.contains("type")) {
        return Vec::new();
    }
    ranges(path, &Source::of(path, text))
}

fn is_typescript(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    [".ts", ".tsx", ".mts", ".cts"]
        .iter()
        .any(|end| path.ends_with(end))
}

/// What stands in `type X = { ... }`, `type X = 'a' | 'b'` and `interface X { ... }`.
pub(super) fn ranges(path: &str, source: &Source) -> Vec<Range<usize>> {
    if !is_typescript(path) {
        return Vec::new();
    }
    static HEAD: OnceLock<Option<Regex>> = OnceLock::new();
    let head = HEAD.get_or_init(|| {
        Regex::new(
            r"(?m)^[ \t]*(?:export\s+)?(?:declare\s+)?(?:type\s+[A-Za-z_$][\w$]*\s*(?:<[^={}]*>)?\s*=\s*|interface\s+[A-Za-z_$][^={};()]*)",
        )
        .ok()
    });
    let mut found = Vec::new();
    for hit in head.iter().flat_map(|head| head.find_iter(&source.bare)) {
        let mut at = hit.end();
        // One part after the other, with a stroke in between.
        while let Some(end) = part(source, at) {
            found.push(at..end);
            let rest = &source.bare[end..];
            let next = rest.trim_start();
            let Some(next) = next.strip_prefix(['|', '&']) else {
                break;
            };
            at = source.bare.len() - next.len();
        }
    }
    found
}

/// The end of the object or the text that starts at `at`, when that is no code that runs.
fn part(source: &Source, at: usize) -> Option<usize> {
    let rest = &source.bare[at..];
    let start = rest
        .trim_start()
        .trim_start_matches(['|', '&'])
        .trim_start();
    let from = source.bare.len() - start.len();
    let sign = start.chars().next()?;
    if matches!(sign, '\'' | '"') {
        return start[1..].find(sign).map(|end| from + end + 2);
    }
    let pair = source
        .pairs
        .iter()
        .find(|p| p.open == from && sign == '{')?;
    static RUNS: OnceLock<Option<Regex>> = OnceLock::new();
    // No type gives a name something or waits. Brackets that were read wrong would.
    let runs = RUNS
        .get_or_init(|| Regex::new(r"[^=!<>]=[^=>]|\bawait\b|\breturn\b\s*[^:?\s]").ok())
        .as_ref()?;
    let inner = &source.bare[pair.open..pair.close];
    (!runs.is_match(inner)).then_some(pair.close + 1)
}
