//! Reads the lines of Python, Ruby and Java for `value`: the function around a line, the two sides
//! of an assignment and the lines that belong together.

use super::receiver::at_top_level;
use super::text_forms::Language;
use super::{extract_call_inner, split_top_level_args};

/// The function around a line: its head with the decorators above it, and the lines of its body.
pub(super) struct Function {
    /// The decorators and annotations above the head.
    above: String,
    pub(super) head: String,
    pub(super) first: usize,
    pub(super) end: usize,
}

impl Function {
    /// The Python function around a line, or the whole file when the line stands in none.
    pub(super) fn around(lines: &[String], line: usize) -> Self {
        let mut least = indent(&lines[line]);
        // the last line of a head over several lines: `) -> None:`
        let mut closes_head = false;
        for at in (0..line).rev() {
            let text = lines[at].trim();
            if text.is_empty() {
                continue;
            }
            let here = indent(&lines[at]);
            let is_def = text.starts_with("def ") || text.starts_with("async def ");
            if is_def && (here < least || (closes_head && here == least)) {
                let mut function = Self::from_head(lines, at, ':');
                function.end = (function.first..lines.len())
                    .find(|&at| !lines[at].trim().is_empty() && indent(&lines[at]) <= here)
                    .unwrap_or(lines.len());
                return function;
            }
            if here < least {
                least = here;
                closes_head = text.starts_with(')');
            }
        }
        Self::none(lines)
    }

    /// The nearest head above a line of Ruby or Java.
    pub(super) fn above(lines: &[String], line: usize, language: Language) -> Self {
        let is_head = |text: &str| match language {
            Language::Ruby => text.starts_with("def "),
            _ => {
                text.contains('(')
                    && ["public ", "private ", "protected ", "static "]
                        .iter()
                        .any(|word| text.starts_with(word))
            }
        };
        let last = if language == Language::Ruby {
            '\n'
        } else {
            '{'
        };
        (0..line)
            .rev()
            .find(|&at| is_head(lines[at].trim()))
            .map_or_else(|| Self::none(lines), |at| Self::from_head(lines, at, last))
    }

    fn none(lines: &[String]) -> Self {
        Self {
            above: String::new(),
            head: String::new(),
            first: 0,
            end: lines.len(),
        }
    }

    /// Reads a head up to the line that ends with `last`. `\n` means one line.
    fn from_head(lines: &[String], at: usize, last: char) -> Self {
        let above = (0..at)
            .rev()
            .take_while(|&at| lines[at].trim().starts_with('@'))
            .last()
            .unwrap_or(at);
        let above = lines[above..at].join("\n");
        let mut head = String::new();
        let mut first = at;
        while first < lines.len() {
            let line = lines[first].trim_end();
            head.push_str(line);
            head.push('\n');
            first += 1;
            if last == '\n' || line.ends_with(last) {
                break;
            }
        }
        Self {
            above,
            head,
            first,
            end: lines.len(),
        }
    }

    /// Whether the framework fills this parameter with a text that a visitor sent.
    pub(super) fn is_handler_parameter(&self, name: &str, language: Language) -> bool {
        let (above, head) = (&self.above, &self.head);
        let Some(open) = head.find('(') else {
            return false;
        };
        let Some((inner, _)) = extract_call_inner(head, open) else {
            return false;
        };
        let parameters = split_top_level_args(&inner);
        // a pattern may leave no room for anything harmful
        let checked = |p: &str| {
            [
                "AfterValidator",
                "BeforeValidator",
                "StringConstraints",
                "Depends",
                "Security",
                "pattern",
                "regex",
                "Pattern",
            ]
            .iter()
            .any(|word| has_word(p, word))
        };
        match language {
            Language::Python => {
                let route = ["route(", "get(", "post(", "put(", "patch(", "delete("]
                    .iter()
                    .any(|method| above.contains(&format!(".{method}")));
                let number = above.contains(&format!("int:{name}>"));
                let in_address = [
                    format!("<{name}>"),
                    format!("<string:{name}>"),
                    format!("<path:{name}>"),
                    format!("{{{name}}}"),
                ]
                .iter()
                .any(|part| above.contains(part));
                route
                    && !number
                    && parameters.iter().any(|p| {
                        let (left, kind) = p.split_once(':').unwrap_or((p, ""));
                        let left = left.split('=').next().unwrap_or_default().trim();
                        left == name
                            && !checked(p)
                            && (has_word(kind, "str") || (kind.is_empty() && in_address))
                    })
            }
            Language::Java => parameters.iter().any(|p| {
                let given = [
                    "@RequestParam",
                    "@PathVariable",
                    "@RequestHeader",
                    "@QueryParam",
                ]
                .iter()
                .any(|mark| p.starts_with(mark));
                let words: Vec<&str> = p.split_whitespace().collect();
                given && !checked(p) && words.ends_with(&["String", name])
            }),
            _ => false,
        }
    }
}

/// The lines of the Python class around a line, and how deep its own names stand.
pub(super) fn class_around(
    lines: &[String],
    line: usize,
) -> Option<(std::ops::Range<usize>, usize)> {
    let mut least = indent(&lines[line]);
    let filled = |at: &usize| !lines[*at].trim().is_empty();
    for at in (0..line).rev().filter(filled) {
        let here = indent(&lines[at]);
        if here < least {
            least = here;
            if lines[at].trim_start().starts_with("class ") {
                let first = (at + 1..lines.len()).find(filled)?;
                let end = (first..lines.len())
                    .filter(filled)
                    .find(|&at| indent(&lines[at]) <= here)
                    .unwrap_or(lines.len());
                return Some((first..end, indent(&lines[first])));
            }
        }
    }
    None
}

/// Cuts at the first `sign` outside quotes and brackets.
pub(super) fn split_once<'e>(e: &'e str, sign: &str) -> Option<(&'e str, &'e str)> {
    let mut at = None;
    at_top_level(e, |idx, _| {
        if e[idx..].starts_with(sign) {
            at = Some(idx);
        }
        at.is_none()
    });
    at.map(|at| (&e[..at], &e[at + sign.len()..]))
}

/// The two sides of the first `=` that sets a value.
pub(super) fn assignment(line: &str) -> Option<(&str, &str)> {
    let mut at = None;
    let mut before = ' ';
    at_top_level(line, |idx, c| {
        let compares = line[idx + c.len_utf8()..].starts_with(['=', '>', '~'])
            || matches!(before, '=' | '!' | '<' | '>');
        if c == '=' && !compares {
            at = Some(idx);
        }
        before = c;
        at.is_none()
    });
    at.map(|at| (line[..at].trim(), &line[at + 1..]))
}

/// Words that say a program changes names in a way the file doesn't show.
const CHANGES_NAMES: &[&str] = &["setattr", "globals", "locals", "vars", "__dict__", "exec"];

/// A Python line with the lines below it that belong to its brackets.
pub(super) struct Statement {
    pub(super) line: usize,
    pub(super) whole: String,
    /// The same without its texts.
    pub(super) code: String,
    pub(super) changes_names: bool,
}

/// The statements of a file, read once for all its queries.
pub(super) fn statements(lines: &[String]) -> Vec<Statement> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = at;
        let mut whole = String::new();
        let mut depth = 0;
        while at < lines.len() {
            let part = lines[at].trim();
            at += 1;
            whole.push_str(part.trim_end_matches('\\'));
            for c in without_texts(part).chars() {
                depth += i32::from(matches!(c, '(' | '[' | '{'))
                    - i32::from(matches!(c, ')' | ']' | '}'));
            }
            if depth <= 0 && !part.ends_with('\\') {
                break;
            }
            whole.push(' ');
        }
        let code = without_texts(&whole);
        out.push(Statement {
            line,
            changes_names: CHANGES_NAMES.iter().any(|word| has_word(&code, word)),
            whole,
            code,
        });
    }
    out
}

/// The line with a blank for each character inside quotes.
pub(super) fn without_texts(line: &str) -> String {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let blank = |c: char| match quote {
        Some(_) if escaped => {
            escaped = false;
            ' '
        }
        Some(q) if c == q => {
            quote = None;
            c
        }
        Some(_) => {
            escaped = c == '\\';
            ' '
        }
        None => {
            quote = matches!(c, '\'' | '"').then_some(c);
            c
        }
    };
    line.chars().map(blank).collect()
}

/// Whether there is no blank outside quotes and brackets.
pub(super) fn is_one_word(e: &str) -> bool {
    let mut one = !e.is_empty();
    at_top_level(e, |_, c| {
        one = !c.is_whitespace();
        one
    });
    one
}

pub(super) fn is_name(e: &str) -> bool {
    e.chars().all(is_name_part) && e.starts_with(|c: char| c.is_alphabetic() || c == '_')
}

pub(super) fn is_name_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub(super) fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !is_name_part(c)).any(|w| w == word)
}

pub(super) fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}
