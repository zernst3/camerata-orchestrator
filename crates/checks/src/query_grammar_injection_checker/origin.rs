//! Where the receiver of a call comes from: `q` in `q.filter(..)` is what `q = session.query(..)`
//! gave it. Other libraries in the same file say nothing about this one call.

use super::receiver::{at_top_level, chain_before, without_quoted_text};

/// How many assignments are followed.
const MOST_STEPS: usize = 6;

/// How many lines one assignment is read.
const MOST_LINES: usize = 30;

/// The names of the chain in front of a call, with its first name followed to what it holds.
pub(super) fn full_chain(code: &[String], line: usize, column: usize) -> Vec<String> {
    let mut chain = chain_before(code, line, column);
    let mut from = line;
    // `(q) => q.filter(..)`: the name is a parameter on this line
    let Some(root) = chain.first() else {
        return chain;
    };
    if code[line][..column]
        .rsplit_once("=>")
        .is_some_and(|(before, _)| has_word(before, root))
    {
        return chain;
    }
    for _ in 0..MOST_STEPS {
        let Some(found) = assignment_above(code, from, &chain[0]) else {
            break;
        };
        let (at, mut origin) = found;
        if origin.is_empty() {
            break;
        }
        origin.extend(chain.drain(1..));
        chain = origin;
        from = at;
    }
    chain
}

/// The nearest assignment to `name` above a line that this line can see, and the chain on its
/// right side.
fn assignment_above(code: &[String], line: usize, name: &str) -> Option<(usize, Vec<String>)> {
    let mut least = indent(&code[line]);
    for at in (0..line).rev() {
        let text = code[at].trim();
        if text.is_empty() {
            continue;
        }
        let here = indent(&code[at]);
        if has_word(text, name) {
            // a name in a block that is closed again is another one
            if here <= least {
                if let Some(value) = value_given_to(text, name) {
                    let mut whole = value.to_string();
                    for below in code[at + 1..line].iter().take(MOST_LINES) {
                        whole.push('\n');
                        whole.push_str(below);
                    }
                    return Some((at, first_chain(&whole)));
                }
            }
            if is_parameter(text, name) {
                return None;
            }
        }
        least = least.min(here);
    }
    None
}

/// `value` in `const name = value` and `name: Type = value`.
fn value_given_to<'l>(line: &'l str, name: &str) -> Option<&'l str> {
    let mut at = None;
    at_top_level(line, |idx, c| {
        if c == '=' {
            at = Some(idx);
        }
        at.is_none()
    });
    let at = at?;
    let value = &line[at + 1..];
    if value.starts_with(['=', '>']) {
        return None;
    }
    let target = line[..at].split(':').next()?.trim();
    let last = target.rsplit(|c: char| !is_name_part(c)).next()?;
    (last == name && !target.contains(',') && !target.ends_with(&format!(".{name}")))
        .then_some(value.trim_start())
}

/// The line gives the name to a function or a loop, so its value comes from elsewhere.
fn is_parameter(line: &str, name: &str) -> bool {
    let asks = ["if", "}", "while", "switch", "return", "elif"]
        .iter()
        .any(|word| line.starts_with(word));
    let head = ["function", "=>", "def ", "func ", "->", "for ", " as "]
        .iter()
        .any(|sign| line.contains(sign))
        || (line.ends_with('{') && line.contains('('));
    if head && !asks {
        return true;
    }
    // a parameter on a line of its own
    line.strip_prefix(name).is_some_and(|rest| {
        rest.is_empty()
            || rest.starts_with([',', ':', '?'])
            || (rest.starts_with('=') && line.ends_with(','))
    })
}

/// The names of the chain that an expression starts with.
fn first_chain(text: &str) -> Vec<String> {
    let mut start = text.trim_start();
    while let Some(rest) = ["await ", "new ", "("]
        .iter()
        .find_map(|word| start.strip_prefix(word))
    {
        start = rest.trim_start();
    }
    let chars = without_quoted_text(start);
    let is_gap = |c: char| c.is_whitespace() || matches!(c, '\\' | '?' | '!');
    let mut names = Vec::new();
    let mut i = 0;
    loop {
        let from = i;
        while i < chars.len() && is_name_part(chars[i]) {
            i += 1;
        }
        if i == from {
            return names;
        }
        names.push(chars[from..i].iter().collect());
        // the type and the arguments: `from<Row>('a')`
        while i < chars.len() && matches!(chars[i], '(' | '[' | '<') {
            let mut depth = 0i32;
            while i < chars.len() {
                depth += i32::from(matches!(chars[i], '(' | '[' | '<'))
                    - i32::from(matches!(chars[i], ')' | ']'))
                    - i32::from(chars[i] == '>' && chars[i - 1] != '=');
                i += 1;
                if depth == 0 {
                    break;
                }
            }
        }
        while i < chars.len() && is_gap(chars[i]) {
            i += 1;
        }
        if chars.get(i) != Some(&'.') {
            return names;
        }
        i += 1;
        while i < chars.len() && is_gap(chars[i]) {
            i += 1;
        }
    }
}

fn is_name_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !is_name_part(c)).any(|w| w == word)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}
