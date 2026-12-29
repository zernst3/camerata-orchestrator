//! The conditions of a file: what they ask, what runs when they hold and whether that leaves the
//! function.

use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::made::given;
use super::source::{words, Function, Pair, Source};

pub(super) struct Condition {
    pub range: Range<usize>,
    /// What runs when it holds.
    pub then: Range<usize>,
    /// It is written the other way round: `unless`, `guard ... else`.
    pub is_turned: bool,
}

/// Every condition of a file.
pub(super) fn conditions(source: &Source) -> Vec<Condition> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let find = FIND.get_or_init(|| Regex::new(r"\b(if|elif|unless|guard)\b[ \t]*(\()?").ok());
    let mut found = Vec::new();
    for hit in find
        .iter()
        .flat_map(|find| find.captures_iter(&source.bare))
    {
        let Some(whole) = hit.get(0) else {
            continue;
        };
        let word = &hit[1];
        let line = source.line_range(source.line(whole.start()));
        let pair = hit
            .get(2)
            .and_then(|open| source.pairs.iter().find(|p| p.open == open.start()));
        let after = pair.map(|pair| source.bare[pair.close + 1..].trim_start());
        // `if (a) and (b):` goes on behind the bracket.
        let is_whole = after.is_some_and(|after| {
            !source.by_indent && !after.starts_with(['&', '|', '=', '!', '.', '<', '>'])
        });
        let from = whole.start() + word.len();
        let (range, body) = match pair.filter(|_| is_whole) {
            Some(pair) => (pair.open + 1..pair.close, pair.close + 1),
            None if source.by_indent => {
                let end = source.bare[from..line.end.max(from)].rfind(':');
                let end = end.map_or(line.end, |end| from + end);
                (from..end, (end + 1).min(source.bare.len()))
            }
            None => {
                let block = source.pairs.iter().filter(|p| p.is_block && p.open > from);
                let Some(block) = block.min_by_key(|p| p.open) else {
                    continue;
                };
                (from..block.open, block.open)
            }
        };
        let head = source.bare[line.start..whole.start()].trim();
        // `return unless ok?(path)`
        let then = if source.by_indent && !head.is_empty() && word != "elif" {
            line.start..whole.start()
        } else {
            body_of(source, body, whole.start())
        };
        found.push(Condition {
            range,
            then,
            is_turned: matches!(word, "unless" | "guard"),
        });
    }
    found
}

/// What runs behind a condition: its block, its one statement, or the lines set further in.
fn body_of(source: &Source, from: usize, at: usize) -> Range<usize> {
    let start = from + (source.bare[from..].len() - source.bare[from..].trim_start().len());
    if source.by_indent {
        let line = source.line_range(source.line(from.saturating_sub(1)));
        if !source.bare[from.min(line.end)..line.end].trim().is_empty() {
            return from..line.end;
        }
        let own = source.indent(at);
        let mut end = line.end;
        for n in source.line(line.start) + 1.. {
            let next = source.line_range(n);
            if next.start >= source.bare.len() {
                break;
            }
            let text = &source.bare[next.clone()];
            if !text.trim().is_empty() && source.indent(next.start) <= own {
                break;
            }
            end = next.end;
        }
        return from.min(end)..end;
    }
    let block = source
        .pairs
        .iter()
        .find(|p| p.open == start && source.bare[start..].starts_with('{'));
    match block {
        Some(block) => block.open + 1..block.close,
        None => start..source.end_of(start),
    }
}

/// Whether the code of a branch always leaves, and whether it does so by throwing.
pub(super) fn leaves(source: &Source, then: &Range<usize>) -> Option<bool> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?:^|[^.\w$])(?:(return|continue|next)\b|(throw|raise|panic!?|abort|exit|die|bail!|notFound|redirect|process\.exit)\b)";
    let find = FIND.get_or_init(|| Regex::new(look).ok()).as_ref()?;
    let text = source.bare.get(then.clone())?;
    let block = source.block(then.start.max(1)).map(|b| b.open);
    let indent = first_indent(source, then);
    let mut hits = find.captures_iter(text).filter_map(|hit| {
        let own = hit.get(1).or_else(|| hit.get(2))?;
        let at = then.start + own.start();
        // `next(error)` calls the one behind and goes on here, and so does a function of the answer:
        // `const { redirect } = res`.
        let is_called = source.bare[at + own.len()..].trim_start().starts_with('(');
        let is_own_name = || !given(source, own.as_str(), &(0..source.bare.len())).is_empty();
        if is_called && own.as_str() == "next" || hit.get(2).is_some() && is_own_name() {
            return None;
        }
        // Not in a branch of its own, and not in a function that is only made there.
        let is_own = source.block(at).map(|b| b.open) == block
            && !source
                .functions
                .iter()
                .any(|f| f.range.contains(&at) && !f.range.contains(&then.start))
            && (!source.by_indent || source.indent(at) == indent)
            && is_always(source, then, at);
        is_own.then(|| hit.get(2).is_some())
    });
    hits.next()
}

fn first_indent(source: &Source, range: &Range<usize>) -> usize {
    let text = &source.bare[range.clone()];
    let at = range.start + (text.len() - text.trim_start().len());
    source.indent(at.min(source.bare.len().saturating_sub(1)))
}

/// The parts of a condition between its `&&` or `||`, and whether all of them have to hold. `None`
/// when it mixes both.
pub(super) fn parts_of(source: &Source, range: &Range<usize>) -> Option<(Vec<Range<usize>>, bool)> {
    let text = source.bare.get(range.clone())?;
    let trimmed = text.trim();
    let start = range.start + (text.len() - text.trim_start().len());
    let is_wrapped = |p: &&Pair| {
        p.open == start && p.close + 1 == start + trimmed.len() && trimmed.starts_with('(')
    };
    if let Some(pair) = source.pairs.iter().find(is_wrapped) {
        return parts_of(source, &(pair.open + 1..pair.close));
    }
    let bytes = text.as_bytes();
    let (mut depth, mut from) = (0i32, 0);
    let mut parts = Vec::new();
    let (mut ands, mut ors) = (0, 0);
    let mut at = 0;
    while at < bytes.len() {
        let rest = &text[at..];
        let is_free = at == 0 || !bytes[at - 1].is_ascii_alphanumeric() && bytes[at - 1] != b'_';
        let joint = ["&&", "||", "and ", "or "].into_iter().find(|joint| {
            depth == 0 && rest.starts_with(joint) && (is_free || !joint.ends_with(' '))
        });
        if let Some(joint) = joint {
            parts.push(range.start + from..range.start + at);
            if matches!(joint, "&&" | "and ") {
                ands += 1;
            } else {
                ors += 1;
            }
            at += joint.len();
            from = at;
            continue;
        }
        match bytes[at] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    parts.push(range.start + from..range.end);
    (ands == 0 || ors == 0).then_some((parts, ands > 0))
}

/// Whether the word at `at` runs whenever the branch does: no other condition stands before it in
/// its statement, or behind it as in `return if strict`.
fn is_always(source: &Source, then: &Range<usize>, at: usize) -> bool {
    const ASKS: &[&str] = &[
        "if", "else", "elif", "unless", "for", "while", "switch", "case", "catch", "except",
        "when", "and", "or",
    ];
    let (start, end) = if source.by_indent {
        let line = source.line_range(source.line(at));
        (line.start, line.end)
    } else {
        (source.statement(at).start, at)
    };
    let own = &source.bare[start.max(then.start).min(at)..end.max(at)];
    !own.contains(['?'])
        && !own.contains("&&")
        && !own.contains("||")
        && !words(own).any(|word| ASKS.contains(&word))
}

/// Whether an error that is thrown at `at` is caught before it leaves the code from `start` on.
pub(super) fn is_caught(source: &Source, at: usize, start: usize) -> bool {
    let blocks = source.pairs.iter().filter(|p| p.is_block);
    let mut around = blocks.filter(|p| start <= p.open && p.open < at && at < p.close);
    let is_tried = |pair: &Pair| source.bare[..pair.open].trim_end().ends_with("try");
    if around.any(is_tried) {
        return true;
    }
    if !source.by_indent {
        return false;
    }
    let mut indent = source.indent(at);
    for n in (source.line(start)..source.line(at)).rev() {
        let line = source.line_range(n);
        let text = source.bare[line.clone()].trim();
        if text.is_empty() || source.indent(line.start) >= indent {
            continue;
        }
        indent = source.indent(line.start);
        if matches!(text, "try:" | "begin") {
            return true;
        }
    }
    false
}

/// Whether the code at `at` runs whenever the body of `function` gets that far: it stands in no branch,
/// and nothing before it has left. A loop and a `try` are no branch.
pub(super) fn runs_always(source: &Source, function: &Function, at: usize) -> bool {
    static BACK: OnceLock<Option<Regex>> = OnceLock::new();
    const GOES_IN: &[&str] = &["for", "while", "with", "try", "do", "async"];
    let start = function.head.end;
    let Some(back) = BACK.get_or_init(|| Regex::new(r"\breturn\b").ok()).as_ref() else {
        return false;
    };
    let text = source.bare.get(start..at.max(start)).unwrap_or_default();
    if back
        .find_iter(text)
        .any(|hit| stands_in(source, function, start + hit.start()))
    {
        return false;
    }
    if source.by_indent {
        let mut indent = source.indent(at);
        for n in (source.line(function.head.start) + 1..source.line(at)).rev() {
            let line = source.line_range(n);
            let own = source.bare[line.clone()].trim();
            if own.is_empty() || source.indent(line.start) >= indent {
                continue;
            }
            indent = source.indent(line.start);
            if !words(own)
                .next()
                .is_some_and(|word| GOES_IN.contains(&word))
            {
                return false;
            }
        }
        return true;
    }
    let blocks = source.pairs.iter().filter(|p| p.is_block);
    let around = blocks.filter(|p| start <= p.open && p.open < at && at < p.close);
    // The first of them is the body itself.
    let mut inner: Vec<&Pair> = around.collect();
    inner.sort_by_key(|p| p.open);
    inner.iter().skip(1).all(|pair| {
        let line = source.line_range(source.line(pair.open)).start;
        let head = source.bare[line..pair.open].trim_start_matches(['}', ' ', '\t']);
        words(head)
            .next()
            .is_some_and(|word| GOES_IN.contains(&word))
    })
}

/// Where the code that an error at `at` jumps over ends: the end of the `try` around it.
pub(super) fn holds_until(source: &Source, function: &Function, at: usize) -> usize {
    let start = function.head.end;
    if source.by_indent {
        return if is_caught(source, at, start) {
            at
        } else {
            function.range.end
        };
    }
    let blocks = source.pairs.iter().filter(|p| p.is_block);
    let around = blocks.filter(|p| start <= p.open && p.open < at && at < p.close);
    let tried = around.filter(|p| source.bare[..p.open].trim_end().ends_with("try"));
    tried.map(|p| p.close).min().unwrap_or(function.range.end)
}

/// Whether the code at `at` belongs to the body of `function` itself and to no function in it.
pub(super) fn stands_in(source: &Source, function: &Function, at: usize) -> bool {
    let is_behind_the_head = function.head.end <= at && at < function.range.end;
    let around = source.around(at);
    is_behind_the_head && around.first().is_some_and(|f| f.range == function.range)
}
