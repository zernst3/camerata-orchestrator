//! Whether a line reads a name of an object: `order.due`, `order["due"]`, `const { due } = order` or
//! `({ due }) =>`.
//!
//! A bare name says nothing: `due: string` and `const due` can be about anything. So the code around the
//! name decides, over several lines when the braces are.

use super::place::Spot;

/// Whether `spot` reads the last part of `name` from an object.
pub(super) fn reads(spot: &Spot<'_>, name: &str) -> bool {
    let name = name.rsplit('.').next().unwrap_or(name);
    holds_whole(spot.line, &format!(".{name}"))
        || spot.line.contains(&format!("[\"{name}\"]"))
        || spot.line.contains(&format!("['{name}']"))
        || is_taken_out(spot, name)
}

/// Whether `end` stands in `line` and is not the beginning of a longer word.
pub(super) fn holds_whole(line: &str, end: &str) -> bool {
    line.match_indices(end).any(|(at, _)| {
        let behind = line[at + end.len()..].chars().next();
        behind.is_none_or(|c| !is_of_a_word(c))
    })
}

fn is_of_a_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether the braces around the name take it out of an object.
fn is_taken_out(spot: &Spot<'_>, name: &str) -> bool {
    let start = spot.line.as_ptr() as usize - spot.text.as_ptr() as usize;
    let mut there = spot.line.match_indices(name).map(|(at, _)| start + at);
    there.any(|at| {
        let (before, behind) = (&spot.text[..at], &spot.text[at + name.len()..]);
        let is_whole = !behind.starts_with(is_of_a_word);
        // `{ due`, `, due`: neither a value nor the end of a longer word.
        let is_a_name = [before, before_a_comment(before)]
            .iter()
            .any(|before| before.trim_end().ends_with(['{', ',']));
        is_whole && is_a_name && is_in_a_pattern(spot.text, at)
    })
}

/// What stands before the comment that `before` ends with, on its last line that isn't empty.
fn before_a_comment(before: &str) -> &str {
    let before = before.trim_end();
    let begin = match before.ends_with("*/") {
        true => before.rfind("/*"),
        false => {
            let line = before.rfind('\n').map_or(0, |at| at + 1);
            before[line..].find("//").map(|at| line + at)
        }
    };
    begin.map_or(before, |at| &before[..at])
}

/// Whether the innermost braces around `at` are the pattern of an assignment, a loop or a function, or stand
/// in one.
fn is_in_a_pattern(text: &str, at: usize) -> bool {
    let mut around_it = around(text, at).filter(|(open, _)| is_at(text, *open, "{"));
    loop {
        let Some((open, close)) = around_it.filter(|(open, _)| !is_at(text, *open, "(")) else {
            return false;
        };
        let (before, behind) = (text[..open].trim_end(), text[close + 1..].trim_start());
        let is_assigned =
            behind.starts_with('=') && !behind.starts_with("==") && !behind.starts_with("=>");
        // `const order: { due: string } = load();` is a type.
        let is_a_type = before.ends_with(':');
        let is_taken = is_assigned || behind.starts_with("of ") || is_declared(before);
        if !is_a_type && is_taken || is_a_parameter(text, open) {
            return true;
        }
        // `{ customer: { due } }` and `[{ due }]`. In `{ late = { due } }` they are a value.
        if !behind.starts_with(['}', ']', ',']) || before.ends_with('=') {
            return false;
        }
        around_it = around(text, open);
    }
}

/// Whether `before` ends with the word that declares names. The type can stand behind the pattern then:
/// `const { due }: Order = order`.
fn is_declared(before: &str) -> bool {
    let word = before.rsplit(|c| !is_of_a_word(c)).next();
    word.is_some_and(|word| ["const", "let", "var"].contains(&word))
}

/// Whether the braces that open at `open` stand among the parameters of a function.
fn is_a_parameter(text: &str, open: usize) -> bool {
    let Some((paren, end)) = around(text, open).filter(|(at, _)| is_at(text, *at, "(")) else {
        return false;
    };
    let (before, behind) = (
        text[paren + 1..open].trim_end(),
        text[end + 1..].trim_start(),
    );
    // `(order: { due: string }) =>` is a type.
    let is_one = before.is_empty() || before.ends_with(',');
    // `): Node {` and `): Node =>`
    let returns = |of: &str| {
        let line = of.lines().next().unwrap_or_default().trim_end();
        line.ends_with('{') || line.contains("=>")
    };
    is_one
        && (behind.starts_with("=>")
            || behind.starts_with('{')
            || behind.strip_prefix(':').is_some_and(returns))
}

fn is_at(text: &str, at: usize, sign: &str) -> bool {
    text[at..].starts_with(sign)
}

/// Where the innermost brackets around `at` open and close.
fn around(text: &str, at: usize) -> Option<(usize, usize)> {
    let signs = || text.bytes().enumerate();
    let (opens, closes) = (b"([{", b")]}");
    let open = first_outside(signs().take(at).rev(), closes, opens)?;
    // A bracket that opens at `at` itself closes again before the one around it.
    let close = first_outside(signs().skip(at), opens, closes)?;
    Some((open, close))
}

/// The first of the `leaving` brackets whose partner is not among `signs`.
fn first_outside(
    signs: impl Iterator<Item = (usize, u8)>,
    entering: &[u8],
    leaving: &[u8],
) -> Option<usize> {
    let mut depth = 0usize;
    for (at, sign) in signs {
        if entering.contains(&sign) {
            depth += 1;
        } else if leaving.contains(&sign) {
            if depth == 0 {
                return Some(at);
            }
            depth -= 1;
        }
    }
    None
}
