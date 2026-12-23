//! The shapes an options argument comes in (#1001): a bound options object read through
//! parentheses, an angle-bracket cast (`<AxiosRequestConfig>request`), a trailing `as`,
//! `satisfies` or `!`, a fallback (`request ?? {}`, `request || {}`), a ternary
//! (`flag ? a : b`) and an `Object.assign` merge. Each part the file shows is read as an options
//! object; a part it does not show (a parameter, an import, a value a call builds) inside a
//! fallback, a ternary or a merge is recorded, so the caller can report the call as Not
//! assessed instead of dropping it. A bare name the file does not show stays as before: a call
//! through a value the file does not show is a false negative by design, stated in the rule.

use std::ops::Range;

use super::super::code::{word_boundary, CodeView};
use super::{arguments, bound_name, closing, object_at, object_of};

/// How deep shapes may nest (`((a ?? b) || c)`) before the reader stops.
const MAX_SHAPE_DEPTH: usize = 8;

/// What one options argument resolves to.
#[derive(Debug, Default)]
pub(super) struct OptionParts {
    /// The options objects the argument may be, each as the range of its braces.
    pub(super) objects: Vec<Range<usize>>,
    /// The shape that holds a part the file does not show, first found: the call may send
    /// options this file cannot read.
    pub(super) unshown: Option<Shape>,
}

/// A shape that chooses or merges its options when the code runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Shape {
    Fallback,
    Ternary,
    Merge,
}

impl Shape {
    /// The shape in a plain phrase, for a Not assessed row.
    pub(super) fn phrase(self) -> &'static str {
        match self {
            Shape::Fallback => "a `??` or `||` fallback",
            Shape::Ternary => "a choice made with `? :`",
            Shape::Merge => "an `Object.assign` merge",
        }
    }
}

/// Read the options argument at `arg` into `out`.
pub(super) fn read(view: &CodeView<'_>, arg: Range<usize>, out: &mut OptionParts) {
    walk(view, arg, None, 0, out);
}

/// `inside` is the shape the argument sits in, if any: only there is a part the file does not
/// show recorded.
fn walk(
    view: &CodeView<'_>,
    arg: Range<usize>,
    inside: Option<Shape>,
    depth: usize,
    out: &mut OptionParts,
) {
    let arg = trimmed(view, arg);
    if arg.is_empty() {
        return;
    }
    let unshown = |out: &mut OptionParts| {
        if let Some(shape) = inside {
            out.unshown.get_or_insert(shape);
        }
    };
    if depth > MAX_SHAPE_DEPTH {
        unshown(out);
        return;
    }
    let code = &view.code[arg.clone()];
    let next = depth + 1;
    // The lowest precedence first: a ternary, then a fallback, then a trailing cast.
    if let Some((yes, no)) = ternary(view, arg.clone()) {
        walk(view, yes, Some(Shape::Ternary), next, out);
        walk(view, no, Some(Shape::Ternary), next, out);
        return;
    }
    if let Some((left, right)) = fallback(view, arg.clone()) {
        walk(view, left, Some(Shape::Fallback), next, out);
        walk(view, right, Some(Shape::Fallback), next, out);
        return;
    }
    if let Some(inner) = without_trailing_cast(view, arg.clone()) {
        return walk(view, inner, inside, next, out);
    }
    if code.starts_with('(') && view.closing_paren(arg.start) == Some(arg.end - 1) {
        return walk(view, arg.start + 1..arg.end - 1, inside, next, out);
    }
    if code.starts_with('<') {
        if let Some(close) = closing(view.code.as_bytes(), arg.start, b'<', b'>') {
            if close + 1 < arg.end {
                return walk(view, close + 1..arg.end, inside, next, out);
            }
        }
    }
    if let Some(sources) = object_assign(view, arg.clone()) {
        for source in sources {
            walk(view, source, Some(Shape::Merge), next, out);
        }
        return;
    }
    if code.starts_with('{') {
        out.objects.extend(object_at(view, arg.start));
        return;
    }
    if is_shown_literal(view, arg.clone()) {
        return;
    }
    let Some(name) = bound_name(code) else {
        // A call, a member or an expression the file builds when it runs.
        return unshown(out);
    };
    match view.initializer_of(name) {
        Some(init) => match object_of(view, init.clone()) {
            Some(object) => out.objects.push(object),
            // A binding to a literal is a value the file shows (a URL the first argument reads),
            // not options; anything else it computes is not shown.
            None if is_shown_literal(view, init) => {}
            None => unshown(out),
        },
        None => unshown(out),
    }
}

/// `arg` without the spaces and line ends around it.
pub(super) fn trimmed(view: &CodeView<'_>, arg: Range<usize>) -> Range<usize> {
    let text = &view.code[arg.clone()];
    let start = arg.start + (text.len() - text.trim_start().len());
    let end = arg.end - (text.len() - text.trim_end().len());
    start..end.max(start)
}

/// Whether the code at `arg` is a value the file shows in full: a string or template literal
/// (masked to spaces in the code view), a number, `null`, `undefined`, `true` or `false`.
fn is_shown_literal(view: &CodeView<'_>, arg: Range<usize>) -> bool {
    let code = view.code[arg.clone()].trim();
    let all_masked = code.is_empty() && view.strings_in(arg).next().is_some();
    all_masked
        || matches!(code, "null" | "undefined" | "true" | "false")
        || code.parse::<f64>().is_ok()
}

/// The byte offsets of `arg` at bracket depth 0, each with its byte.
pub(super) fn top_level(view: &CodeView<'_>, arg: Range<usize>) -> Vec<(usize, u8)> {
    let bytes = view.code.as_bytes();
    let mut depth = 0usize;
    let mut out = Vec::new();
    for i in arg {
        let b = bytes[i];
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push((i, b)),
            _ => {}
        }
    }
    out
}

/// The two branches of a ternary at the top level of `arg` (`cond ? yes : no`). A `?` of `??`
/// or `?.` is not one; a nested ternary in a branch is read by the branch.
fn ternary(view: &CodeView<'_>, arg: Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    let bytes = view.code.as_bytes();
    let top = top_level(view, arg.clone());
    let lone_question = |i: usize| {
        bytes[i] == b'?'
            && bytes.get(i + 1).is_some_and(|n| *n != b'?' && *n != b'.')
            && (i == 0 || bytes[i - 1] != b'?')
    };
    let question = top.iter().map(|(i, _)| *i).find(|i| lone_question(*i))?;
    let mut nested = 0usize;
    let colon = top
        .iter()
        .map(|(i, _)| *i)
        .filter(|i| *i > question)
        .find(|i| {
            if lone_question(*i) {
                nested += 1;
            } else if bytes[*i] == b':' {
                if nested == 0 {
                    return true;
                }
                nested -= 1;
            }
            false
        })?;
    Some((question + 1..colon, colon + 1..arg.end))
}

/// The two sides of the first `??` or `||` at the top level of `arg`.
fn fallback(view: &CodeView<'_>, arg: Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    let bytes = view.code.as_bytes();
    let at = top_level(view, arg.clone())
        .into_iter()
        .find_map(|(i, b)| {
            let pair = bytes.get(i + 1).copied();
            ((b == b'?' && pair == Some(b'?')) || (b == b'|' && pair == Some(b'|'))).then_some(i)
        })?;
    Some((arg.start..at, at + 2..arg.end))
}

/// `arg` without a trailing type assertion at its top level: `x as T`, `x satisfies T` or a
/// non-null `x!`.
pub(super) fn without_trailing_cast(
    view: &CodeView<'_>,
    arg: Range<usize>,
) -> Option<Range<usize>> {
    let code = view.code.as_str();
    if code[arg.clone()].ends_with('!') {
        return Some(arg.start..arg.end - 1);
    }
    let top: Vec<usize> = top_level(view, arg.clone())
        .into_iter()
        .map(|(i, _)| i)
        .collect();
    ["as", "satisfies"].iter().find_map(|kw| {
        top.iter()
            .copied()
            .find(|i| {
                code[*i..].starts_with(kw)
                    && i + kw.len() <= arg.end
                    && *i > arg.start
                    && word_boundary(code, *i, i + kw.len())
                    && top.contains(&(i + kw.len()))
            })
            .map(|i| arg.start..i)
    })
}

/// The source arguments of an `Object.assign(...)` call that is the whole of `arg`.
fn object_assign(view: &CodeView<'_>, arg: Range<usize>) -> Option<Vec<Range<usize>>> {
    let code = view.code.as_str();
    let text = &code[arg.clone()];
    let rest = text.strip_prefix("Object")?.trim_start();
    let rest = rest.strip_prefix('.')?.trim_start();
    let rest = rest.strip_prefix("assign")?;
    if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$') {
        return None;
    }
    let rest = rest.trim_start();
    if !rest.starts_with('(') {
        return None;
    }
    let open = arg.end - rest.len();
    let close = view.closing_paren(open)?;
    (close + 1 == arg.end).then(|| arguments(view, open..close + 1))
}
