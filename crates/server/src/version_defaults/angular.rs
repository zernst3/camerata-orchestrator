//! What an Angular class decorator says about change detection and about standalone.

use std::path::Path;

use regex::Regex;

use super::Written;
use crate::dep_upgrade_groups::read_inside;
use crate::onboard::Finding;

/// What the component at `row`'s place says about its change detection strategy.
pub(super) fn change_detection_written(root: &Path, row: &Finding) -> Written {
    written(root, row, "Component", "changeDetection")
}

/// What the class at `row`'s place says about being standalone.
pub(super) fn standalone_written(root: &Path, row: &Finding) -> Written {
    written(root, row, "Component|Directive|Pipe", "standalone")
}

/// One decorated class: its lines from the decorator to the line that opens the class body, and
/// whether the decorator holds the property.
struct Decorated {
    first_line: usize,
    last_line: usize,
    states: bool,
}

/// A row on the decorator or class line of a class whose decorator does not hold `property` says
/// the line is missing. A row above the first class (on the imports) is about the whole file, so
/// one class that holds the property makes it stated. A row inside a class body is about the code
/// there and counts as stated, as does one on a file with no such class.
fn written(root: &Path, row: &Finding, decorators: &str, property: &str) -> Written {
    let Ok(root_real) = std::fs::canonicalize(root) else {
        return Written::Stated;
    };
    let Some(text) = read_inside(&root.join(&row.path), &root_real) else {
        return Written::Stated;
    };
    let classes = decorated(&text, decorators, property);
    let missing = match classes.iter().rev().find(|c| c.first_line <= row.line) {
        Some(class) => row.line <= class.last_line && !class.states,
        None => !classes.is_empty() && classes.iter().all(|c| !c.states),
    };
    if missing {
        Written::Missing
    } else {
        Written::Stated
    }
}

fn decorated(text: &str, decorators: &str, property: &str) -> Vec<Decorated> {
    let code = code_only(text);
    let (Ok(open), Ok(property)) = (
        Regex::new(&format!(r"@(?:{decorators})\s*\(")),
        Regex::new(&format!(r"\b{property}\s*[:,}}]")),
    ) else {
        return Vec::new();
    };
    let line_at = |at: usize| code[..at].matches('\n').count() + 1;
    open.find_iter(&code)
        .map(|m| {
            let close = closing_paren(&code, m.end());
            let body = code[close..].find('{').map_or(close, |i| close + i);
            Decorated {
                first_line: line_at(m.start()),
                last_line: line_at(body),
                states: property.is_match(&code[m.end()..close]),
            }
        })
        .collect()
}

/// The place of the `)` that closes a `(` just before `from`, or the end of `code`.
fn closing_paren(code: &str, from: usize) -> usize {
    let mut depth = 1usize;
    for (i, c) in code[from..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return from + i;
        }
    }
    code.len()
}

/// `text` with every character of its strings and comments replaced by a space and its line
/// breaks kept, so an inline template or a comment that names the property is not read as code.
fn code_only(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' | '`' => {
                out.push(' ');
                while let Some(s) = chars.next() {
                    out.push(blank(s));
                    if s == '\\' {
                        out.extend(chars.next().map(blank));
                    } else if s == c || (s == '\n' && c != '`') {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                for s in chars.by_ref() {
                    out.push(blank(s));
                    if s == '\n' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                let mut prev = ' ';
                chars.next();
                for s in chars.by_ref() {
                    out.push(blank(s));
                    if prev == '*' && s == '/' {
                        break;
                    }
                    prev = s;
                }
            }
            _ => out.push(c),
        }
    }
    out
}
