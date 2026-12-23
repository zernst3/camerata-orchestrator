//! Where a name in the same file gets its value from: its binding, a React hook, a destructuring,
//! a default, a class field, an object's member or a function of the file.

use std::ops::Range;

use super::super::code::{is_ident_char, statement_end, CodeView};
use super::shapes::trimmed;
use super::{closing, object_at, option_values, value_end};

/// React hooks whose first argument is the value they give back (or a function that makes it).
const VALUE_HOOKS: &[&str] = &["useState", "useRef", "useMemo"];

/// The same-file code the names in `value` get their value from.
pub(super) fn sources(view: &CodeView<'_>, value: Range<usize>) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    let mut out: Vec<Range<usize>> = hook_value(view, value.clone()).into_iter().collect();
    for name in view.identifiers_in(value.clone()) {
        for at in view.word_offsets(name) {
            // A member is read with its object.
            if !value.contains(&at) || is_member(code, at) {
                continue;
            }
            let bound = bound_to(view, name);
            let Some(member) = member_after(code, at + name.len()) else {
                out.extend(bound);
                continue;
            };
            out.extend(members_of(view, bound, member));
            out.extend(assigned(view, member, true));
            if name == "this" || !words_after(view, "class", name).is_empty() {
                out.extend(assigned(view, member, false));
            }
        }
    }
    out
}

/// Everything the file sets the variable `name` to.
fn bound_to(view: &CodeView<'_>, name: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = view.initializer_of(name).into_iter().collect();
    out.extend(assigned(view, name, false));
    out.extend(destructured(view, name));
    let bytes = view.code.as_bytes();
    out.extend(
        words_after(view, "function", name)
            .into_iter()
            .filter_map(|end| {
                let open = end + view.code[end..].find('(')?;
                let close = closing(bytes, open, b'(', b')')?;
                object_at(view, close + view.code[close..].find('{')?)
            }),
    );
    out
}

/// The `member` entries of each object among `bound`, and the whole of what is no object literal.
fn members_of(view: &CodeView<'_>, bound: Vec<Range<usize>>, member: &str) -> Vec<Range<usize>> {
    bound
        .into_iter()
        .flat_map(|source| {
            if view.code[source.clone()].trim_start().starts_with('{') {
                option_values(view, source, &[member])
            } else {
                vec![source]
            }
        })
        .collect()
}

/// What `useState(x)`, `useRef(x)` or `useMemo(() => x)` starts with, when `value` is such a call.
fn hook_value(view: &CodeView<'_>, value: Range<usize>) -> Option<Range<usize>> {
    let code = view.code.as_str();
    let text = code[value.clone()].trim_start();
    let text = text.strip_prefix("React.").unwrap_or(text);
    let rest = VALUE_HOOKS
        .iter()
        .find_map(|hook| text.strip_prefix(hook))?;
    if !rest.trim_start().starts_with(['(', '<']) {
        return None;
    }
    let from = value.end - rest.len();
    let open = from + rest.find('(')?;
    let argument = open + 1..value_end(code.as_bytes(), open + 1);
    match code[argument.clone()].find("=>") {
        Some(arrow) => Some(argument.start + arrow + 2..argument.end),
        None => Some(argument),
    }
}

/// What a destructuring gives `name`: `const [name, set] = x` (with what `set` is called with),
/// `const { name } = x` and `const { member: name } = x`.
fn destructured(view: &CodeView<'_>, name: &str) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    for at in view.word_offsets(name) {
        let Some(open) = opening_bracket(bytes, at) else {
            continue;
        };
        let declares = ["const", "let", "var"]
            .iter()
            .any(|kw| code[..open].trim_end().ends_with(kw));
        let (left, right) = if bytes[open] == b'[' {
            (b'[', b']')
        } else {
            (b'{', b'}')
        };
        let Some(close) = closing(bytes, open, left, right).filter(|_| declares) else {
            continue;
        };
        let Some(equals) = code[close..].find('=').map(|i| close + i) else {
            continue;
        };
        let init = equals + 1..statement_end(bytes, equals + 1);
        if left == b'[' {
            out.push(init);
            let setter = code[at + name.len()..close].trim_start_matches([',', ' ']);
            let end = setter.find(|c| !is_ident_char(c)).unwrap_or(setter.len());
            out.extend(calls_of(view, &setter[..end]));
            continue;
        }
        let member = code[open + 1..at]
            .trim_end()
            .strip_suffix(':')
            .map_or(name, |key| {
                key.rsplit(|c| !is_ident_char(c)).next().unwrap_or(name)
            });
        let text = code[init.clone()].trim();
        if text.ends_with(".env") {
            out.push(open..init.end); // the pattern names the variable
        } else if !text.is_empty() && text.chars().all(is_ident_char) {
            let bound = bound_to_simply(view, text);
            out.extend(members_of(view, bound, member));
        } else {
            out.extend(members_of(view, vec![init], member));
        }
    }
    out
}

/// The bindings of `name` without its own destructuring, so that two patterns that name each
/// other end.
fn bound_to_simply(view: &CodeView<'_>, name: &str) -> Vec<Range<usize>> {
    view.initializer_of(name)
        .into_iter()
        .chain(assigned(view, name, false))
        .collect()
}

/// The first argument of each call of `function`.
fn calls_of(view: &CodeView<'_>, function: &str) -> Vec<Range<usize>> {
    if function.is_empty() {
        return Vec::new();
    }
    view.word_offsets(function)
        .into_iter()
        .map(|at| at + function.len())
        .filter(|end| view.code[*end..].starts_with('('))
        .map(|open| open + 1..value_end(view.code.as_bytes(), open + 1))
        .collect()
}

/// Where the bracket opens that holds `at` directly.
fn opening_bracket(bytes: &[u8], at: usize) -> Option<usize> {
    let mut depth = 0usize;
    for i in (0..at).rev() {
        match bytes[i] {
            b')' | b']' | b'}' => depth += 1,
            b'[' | b'{' if depth == 0 => return Some(i),
            b'(' if depth == 0 => return None,
            b'(' | b'[' | b'{' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The ends of each `name` that follows the word `keyword` (`function name`, `class name`).
fn words_after(view: &CodeView<'_>, keyword: &str, name: &str) -> Vec<usize> {
    view.word_offsets(name)
        .into_iter()
        .filter(|at| {
            let before = view.code[..*at].trim_end();
            before
                .strip_suffix(keyword)
                .is_some_and(|rest| !rest.ends_with(is_ident_char) && before.len() < *at)
        })
        .map(|at| at + name.len())
        .collect()
}

pub(super) fn is_member(code: &str, at: usize) -> bool {
    let before = code[..at].trim_end();
    before.ends_with('.') && !before.ends_with("...")
}

/// The name after a `.` or `?.` that follows `end`.
fn member_after(code: &str, end: usize) -> Option<&str> {
    let after = code[end..].trim_start();
    let rest = after
        .strip_prefix("?.")
        .or_else(|| after.strip_prefix('.'))?;
    let rest = rest.trim_start();
    let end = rest.find(|c| !is_ident_char(c)).unwrap_or(rest.len());
    (end > 0).then_some(&rest[..end])
}

/// Every value the file assigns to the variable `name`, or to a member of that name
/// (`client.name = value`). A JSX attribute (`name={value}`) reads the same, up to its brace.
pub(super) fn assigned(view: &CodeView<'_>, name: &str, member: bool) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    view.word_offsets(name)
        .into_iter()
        .filter(|at| is_member(code, *at) == member)
        .filter_map(|at| {
            let value = code[at + name.len()..].trim_start().strip_prefix('=')?;
            if value.starts_with(['=', '>']) {
                return None;
            }
            let start = code.len() - value.len();
            let text = trimmed(view, start..statement_end(code.as_bytes(), start));
            let attribute = view
                .strings
                .iter()
                .find(|s| s.range.start == start)
                .map(|s| s.range.clone());
            attribute
                .or_else(|| object_at(view, text.start))
                .or(Some(start..text.end.max(start)))
        })
        .collect()
}
