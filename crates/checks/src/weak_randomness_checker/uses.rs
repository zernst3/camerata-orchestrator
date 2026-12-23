//! Whether every use of a weak value is harmless: compared, waited for, kept as a date or joined
//! with a secure one. A use that is not one of these whole shapes is not read, and one such use
//! anywhere in the file is enough to say nothing.

use super::credential::words;
use super::{assignment_target, chooses, enclosing_call_name, find_word};
use crate::query_grammar_injection_checker::text::{closing_bracket, code_chars, operands};

/// How many names a value is followed through.
const STEPS: usize = 4;

/// Why the rule text calls a place correct. Never a guess from a name alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Correct {
    /// The value is only compared, waited for or kept as a date.
    InUse,
    SecureSource,
}

/// Calls that wait: what they are given is a delay.
const WAITS: &[&str] = &["sleep", "settimeout", "setinterval", "delay", "wait"];

/// Calls that keep a number a number and a date a date.
const PLAIN_CALLS: &[&str] = &[
    "new Date",
    "Math.floor",
    "Math.round",
    "Math.ceil",
    "Math.trunc",
    "Math.abs",
    "Number",
    "int",
    "round",
    "abs",
];

/// Secure sources with the fewest characters or bytes that can't be guessed: 8 random bytes. None
/// in the brackets is enough, but for the last ones it is the only form.
const SECURE_CALLS: &[(&str, u32)] = &[
    ("randomBytes", 8),
    ("token_hex", 8),
    ("token_urlsafe", 8),
    ("urandom", 8),
    ("nanoid", 11),
    ("randomUUID", u32::MAX),
    ("uuid4", u32::MAX),
];

/// The code of a file without comments, and whether the weak source is a clock.
pub(super) struct Uses<'a> {
    pub(super) code: &'a [String],
    pub(super) is_time: bool,
}

impl Uses<'_> {
    /// What makes the value in line `idx` at `at..end` correct, when all of its uses are read.
    pub(super) fn why_correct(&self, idx: usize, at: usize, end: usize) -> Option<Correct> {
        self.why(idx, at, end, STEPS)
    }

    /// Whether the value is kept as a number under a name that nothing else in the file holds.
    pub(super) fn is_kept_and_unused(&self, idx: usize, at: usize, end: usize) -> bool {
        let line = &self.code[idx];
        let name = kept_under(&line[..at], &line[end..]);
        !self.goes_on(idx, &line[end..])
            && name.is_some_and(|name| {
                let times = self.code.iter().map(|line| all_words(line, &name).len());
                times.sum::<usize>() == 1
            })
    }

    fn why(&self, idx: usize, at: usize, end: usize, steps: usize) -> Option<Correct> {
        let line = &self.code[idx];
        let (before, after) = (&line[..at], &line[end..]);
        if is_compared(before, after) || is_waited_for(before, after) {
            return Some(Correct::InUse);
        }
        if is_joined_with_a_secure_part(self.code, line, at) && !self.is_cut_later(before) {
            return Some(Correct::SecureSource);
        }
        let name = kept_under(before, after).filter(|_| !self.goes_on(idx, after))?;
        let is_date = self.is_time && is_date_name(&name);
        // A field of an object goes where the file does not show; only a date says what it is.
        if steps == 0 || !(is_date || sets_a_local(before, &name)) {
            return None;
        }
        let mut found = is_date.then_some(Correct::InUse);
        for (idx, line) in self.code.iter().enumerate() {
            for at in all_words(line, &name) {
                let (before, after) = (&line[..at], &line[at + name.len()..]);
                let is_of_another = !is_date && before.ends_with('.');
                if is_of_another
                    || is_no_read(before, after)
                    || (is_date && is_a_field(before, after))
                {
                    continue;
                }
                found = found.max(Some(self.why(idx, at, at + name.len(), steps - 1)?));
            }
        }
        found
    }

    /// Whether the file takes a part of the text that `before` gives a name to.
    fn is_cut_later(&self, before: &str) -> bool {
        assignment_target(before).is_some_and(|name| {
            self.code.iter().any(|line| {
                let mut ends = all_words(line, &name).into_iter().map(|at| at + name.len());
                ends.any(|end| line[end..].starts_with(['.', '[', '?']))
            })
        })
    }

    /// Whether the expression that ends in `after` goes on in the next line.
    fn goes_on(&self, idx: usize, after: &str) -> bool {
        let next = self.code[idx + 1..].iter().find(|l| !l.trim().is_empty());
        after.trim_end().ends_with(['+', '-', '*', '/'])
            || next.is_some_and(|l| {
                l.trim()
                    .starts_with(['.', '+', '-', '*', '/', '?', '|', '&'])
            })
    }
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// The places where `name` stands as a word.
fn all_words(line: &str, name: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = find_word(&line[from..], name) {
        out.push(from + at);
        from += at + name.len();
    }
    out
}

/// Whether the bracket that ends `text` only groups a number or a date.
fn opens_plainly(text: &str) -> bool {
    let head = text.strip_suffix('(').unwrap_or(text);
    !head.ends_with(is_name)
        || PLAIN_CALLS.iter().any(|call| {
            head.strip_suffix(call)
                .is_some_and(|rest| !rest.ends_with(|c| is_name(c) || c == '.'))
        })
}

/// What stands in front of the numbers and names that are added to a value.
fn left_of_sum(before: &str) -> &str {
    let mut left = before;
    loop {
        left =
            left.trim_end_matches(|c| is_name(c) || matches!(c, '.' | ' ' | '+' | '-' | '*' | '/'));
        if !left.ends_with('(') {
            return left;
        }
        // `new Date(` loses its words in the next round.
        if !opens_plainly(left) {
            return left;
        }
        left = &left[..left.len() - 1];
    }
}

/// What follows them. `None` when a call follows that is not known to keep the value.
fn right_of_sum<'a>(before: &str, after: &'a str) -> Option<&'a str> {
    let mut opened: Vec<usize> = Vec::new();
    for (at, c) in code_chars(before) {
        match c {
            '(' => opened.push(at),
            ')' => drop(opened.pop()),
            _ => {}
        }
    }
    let mut inner = 0;
    let mut rest = after;
    loop {
        for known in [".toISOString()", ".getTime()"] {
            rest = rest.strip_prefix(known).unwrap_or(rest);
        }
        let Some(c) = rest.chars().next() else {
            return Some(rest);
        };
        match c {
            '(' if after[..after.len() - rest.len()].ends_with(is_name) => return None,
            '(' => inner += 1,
            ')' if inner > 0 => inner -= 1,
            // The end of the call that takes the value ends the sum as well.
            ')' => match opened.pop() {
                Some(at) if opens_plainly(&before[..=at]) => {}
                _ => return Some(rest),
            },
            c if is_name(c) || matches!(c, '.' | ' ' | '+' | '-' | '*' | '/') => {}
            _ => return Some(rest),
        }
        rest = &rest[c.len_utf8()..];
    }
}

/// Whether a sum with the value in it is one side of `<` or `>`. Without spaces around it, the
/// sign may be a type (`<any>x`).
fn is_compared(before: &str, after: &str) -> bool {
    let left = left_of_sum(before);
    let signs = ["<", ">", "<=", ">="];
    let is_left = before[left.len()..].starts_with(' ')
        && signs.iter().any(|s| left.ends_with(&format!(" {s}")));
    let is_right = right_of_sum(before, after).is_some_and(|right| {
        after[..after.len() - right.len()].ends_with(' ')
            && signs.iter().any(|s| right.starts_with(&format!("{s} ")))
    });
    is_left || is_right
}

/// Whether the value is all that a call that waits is given, and nobody keeps what it gives back.
fn is_waited_for(before: &str, after: &str) -> bool {
    let waits =
        enclosing_call_name(before).is_some_and(|c| WAITS.contains(&c.to_lowercase().as_str()));
    waits
        && left_of_sum(before).ends_with(['(', ','])
        // What follows the delay in `setTimeout(f, 0, x)` is given to `f`.
        && before.matches(',').count() < 2
        && right_of_sum(before, after).is_some_and(|right| right.starts_with(')'))
        && assignment_target(before).is_none()
        && !before.trim_start().starts_with("return")
}

/// The name that a sum with the value in it is kept under, as it is: `name = value` or
/// `name: value`.
fn kept_under(before: &str, after: &str) -> Option<String> {
    let right = right_of_sum(before, after)?;
    let left = left_of_sum(before);
    let is_whole = right.is_empty() || right.starts_with([',', ';', '}', ')']);
    let head = left.strip_suffix(['=', ':'])?;
    let is_plain = !head.ends_with(['=', '!', '<', '>', '+', '-', '*', '/', '|', '&', ':', '?']);
    let is_choice = left.ends_with(':') && chooses(&head.chars().collect::<Vec<_>>());
    if !is_whole || !is_plain || is_choice {
        return None;
    }
    let head = head.trim_end().trim_end_matches(['"', '\'']);
    let name = &head[head.trim_end_matches(is_name).len()..];
    (!name.is_empty()).then(|| name.to_string())
}

/// Whether `before` sets a local with that name.
fn sets_a_local(before: &str, name: &str) -> bool {
    let line = before.trim_start();
    let line = ["const ", "let ", "var "]
        .iter()
        .find_map(|word| line.strip_prefix(word))
        .unwrap_or(line);
    line.strip_prefix(name)
        .is_some_and(|rest| rest.trim_start().starts_with('='))
}

/// Whether a name dates something by its last word.
fn is_date_name(name: &str) -> bool {
    matches!(
        words(name).last().map(String::as_str),
        Some("at" | "exp" | "expiration" | "expires" | "expiry" | "iat" | "timestamp")
    )
}

/// Whether a name is set, declared or only written in quotes there.
fn is_no_read(before: &str, after: &str) -> bool {
    let (before, after) = (before.trim_end(), after.trim_start());
    let is_set = after.starts_with('=') && !after.starts_with("==");
    let is_key = after.trim_start_matches(['?', '"', '\'']).starts_with(':')
        && (before.is_empty() || before.ends_with(['{', ',', '(', '"', '\'']));
    let is_quoted = before
        .strip_suffix(['"', '\''])
        .is_some_and(|rest| !rest.ends_with('['))
        && after.starts_with(['"', '\'']);
    is_set || is_key || is_quoted
}

/// Whether a name stands alone in the braces of an object, which keep it under that name.
fn is_a_field(before: &str, after: &str) -> bool {
    let mut open = Vec::new();
    for (_, c) in code_chars(before) {
        match c {
            '(' | '[' | '{' => open.push(c),
            ')' | ']' | '}' => drop(open.pop()),
            _ => {}
        }
    }
    open.last() == Some(&'{')
        && !before.trim_end().ends_with('$')
        && before.trim_end().ends_with(['{', ','])
        && after.trim_start().starts_with([',', '}'])
}

/// Whether the value at byte `at` is joined to a whole secure one in the same text. Not when one
/// of the two is only one of several ways (`crypto.randomUUID?.() ?? Math.random()`).
fn is_joined_with_a_secure_part(file: &[String], code: &str, at: usize) -> bool {
    let (from, to) = own_part(code, at);
    let Some(sets) = code[from..at].find(['=', ':']) else {
        return false;
    };
    let text = &code[from + sets + 1..to];
    let is_a_choice = ["?", "||", "&&", ",", " or ", " and ", " if "]
        .iter()
        .any(|word| text.contains(word));
    // `const crypto = { randomUUID: () => Math.random() }`
    let is_made_here = |part: &str| {
        let root = part.split(|c| !is_name(c)).next().unwrap_or_default();
        file.iter().any(|line| {
            let line = line.trim_start().trim_start_matches("export ");
            let declared = ["const ", "let ", "var ", "async ", "function ", "def "]
                .iter()
                .fold(line, |rest, word| rest.trim_start_matches(word));
            declared.strip_prefix(root).is_some_and(|rest| {
                let is_loaded = rest.contains("require(");
                (rest.trim_start().starts_with('=') && !is_loaded)
                    || (declared.len() < line.len() && rest.starts_with('('))
            })
        })
    };
    !is_a_choice
        && operands(text)
            .iter()
            .any(|(part, _)| is_secure(part) && !is_made_here(part))
}

/// `crypto.randomBytes(16).toString('hex')`, `secrets.token_hex(16)` and the like, and nothing else.
fn is_secure(part: &str) -> bool {
    let part = [
        ".toString('hex')",
        ".toString('base64')",
        ".toString('base64url')",
        ".hex()",
    ]
    .iter()
    .find_map(|end| part.strip_suffix(end))
    .unwrap_or(part);
    let part = part
        .strip_prefix("str(")
        .and_then(|p| p.strip_suffix(')'))
        .unwrap_or(part);
    let Some(open) = part.find('(') else {
        return false;
    };
    let count = part[open + 1..].trim_end_matches(')').trim();
    let path = &part[..open];
    let name = path.rsplit('.').next().unwrap_or(path);
    closing_bracket(&part[open..]) == Some(part.len() - open - 1)
        && path.chars().all(|c| is_name(c) || c == '.')
        && SECURE_CALLS.iter().any(|(call, least)| {
            *call == name && (count.is_empty() || count.parse::<u32>().is_ok_and(|n| n >= *least))
        })
}

/// Where the statement, or the field of an object literal, that holds byte `at` starts and ends.
fn own_part(code: &str, at: usize) -> (usize, usize) {
    let mut open: Vec<(char, usize)> = Vec::new();
    for (i, c) in code[..at].char_indices() {
        match c {
            '(' | '[' => open.push((c, i)),
            '{' if !code[..i].ends_with('$') => open.push((c, i)),
            '{' => open.push(('$', i)),
            ')' | ']' | '}' => drop(open.pop()),
            _ => {}
        }
    }
    let from = open
        .iter()
        .rposition(|(c, _)| *c == '{')
        .map_or(0, |o| open[o].1 + 1);
    let mut start = from;
    let mut depth = 0i32;
    for (i, c) in code[from..].char_indices().map(|(i, c)| (from + i, c)) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return (start, i.max(at)),
            ')' | ']' | '}' => depth -= 1,
            ',' | ';' if depth == 0 && i < at => start = i + 1,
            ',' | ';' if depth == 0 => return (start, i),
            _ => {}
        }
    }
    (start, code.len())
}
