//! How Python puts a value into a text (#1741): an f-string, `.format(..)`, `%`, a sum, and texts
//! that stand side by side.
//!
//! Not read, and so silent: a list that is joined (`"".join([..])`), `string.Template`, `.format`
//! or `%` on a name that holds the text, a method call on the finished text (`f"..".strip()`) and
//! a text inside another call.

use super::receiver::named_argument;
use super::text::{
    closing_brace, closing_bracket, is_literal, split_top_level, string_end, top_level,
    triple_quoted, without_outer_brackets, Piece,
};

const SUM: &str = "string concatenation (`+`)";

/// Stands for a string that goes over several lines. It has a call's brackets, so nothing takes
/// it for a name or a constant.
const LONG_TEXT: &str = "text_over_several_lines()";

/// A text with the way its values go in.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Text {
    pub(super) pieces: Vec<Piece>,
    pub(super) how: &'static str,
}

impl Text {
    /// Whether values go into it by a plain sum only.
    pub(super) fn is_a_sum(&self) -> bool {
        self.how == SUM
    }
}

/// Reads `expr` as a text that is put together from values. `None` for everything else, also for
/// a text with nothing in it that changes.
pub(super) fn read(expr: &str) -> Option<Text> {
    let text = sum(expr);
    let has_value = text.pieces.iter().any(|p| matches!(p, Piece::Value(_)));
    let is_one_value = matches!(text.pieces.as_slice(), [Piece::Value(_)]) && text.is_a_sum();
    (has_value && !is_one_value).then_some(text)
}

/// The parts of `expr`. An expression that is no text is one value.
pub(super) fn pieces(expr: &str) -> Vec<Piece> {
    sum(expr).pieces
}

fn sum(expr: &str) -> Text {
    let mut out = Text {
        pieces: Vec::new(),
        how: SUM,
    };
    for segment in split_top_level(without_outer_brackets(expr), '+') {
        if let Some(part) = term(&segment) {
            out.pieces.extend(part.pieces);
            if out.is_a_sum() {
                out.how = part.how;
            }
        } else if is_literal(&segment) {
            out.pieces.push(Piece::Text(segment));
        } else {
            out.pieces.push(Piece::Value(segment));
        }
    }
    out
}

/// One part of a sum, if it is a text.
fn term(expr: &str) -> Option<Text> {
    let inner = without_outer_brackets(expr);
    if inner.len() < expr.trim().len() {
        let text = sum(inner);
        let is_no_text = matches!(text.pieces.as_slice(), [Piece::Value(_)]) && text.is_a_sum();
        return (!is_no_text).then_some(text);
    }
    literals(inner)
        .or_else(|| percent(inner))
        .or_else(|| format_call(inner))
}

/// One string, or several side by side (`"a" f"b"`), and nothing else.
fn literals(expr: &str) -> Option<Text> {
    let mut pieces = Vec::new();
    let mut how = SUM;
    let mut rest = expr.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let letters = rest.chars().take_while(char::is_ascii_alphabetic).count();
        let prefix = rest[..letters].to_ascii_lowercase();
        if letters > 2 || !prefix.chars().all(|c| "rbfu".contains(c)) {
            return None;
        }
        let quoted = &rest[letters..];
        if !quoted.starts_with(['"', '\'']) {
            return None;
        }
        let holds_values = prefix.contains('f');
        let end = string_end(quoted, holds_values)?;
        let marks = if triple_quoted(quoted).is_some() {
            3
        } else {
            1
        };
        let text = quoted.get(marks..end - marks)?;
        if holds_values {
            how = "an f-string (`{...}`)";
            for part in fields(text) {
                pieces.push(match part {
                    Part::Text(text) => Piece::Text(text),
                    Part::Field(field) => match value_of(&field) {
                        Some(value) => Piece::Value(value.to_string()),
                        None => Piece::Text(String::new()),
                    },
                });
            }
        } else {
            pieces.push(Piece::Text(text.to_string()));
        }
        rest = quoted[end..].trim_start();
    }
    Some(Text { pieces, how })
}

/// `"name.eq.%s" % name`
fn percent(expr: &str) -> Option<Text> {
    let at = top_level(expr).into_iter().find(|(_, c)| *c == '%')?.0;
    let mut pieces = literals(without_outer_brackets(&expr[..at]))?.pieces;
    let right = expr[at + 1..].trim();
    let is_group = right.starts_with(['(', '{']) && closing_bracket(right) == Some(right.len() - 1);
    let values: Vec<String> = if is_group {
        split_top_level(&right[1..right.len() - 1], ',')
            .iter()
            .filter(|entry| !entry.is_empty())
            .map(|entry| after_key(entry).to_string())
            .collect()
    } else {
        vec![right.to_string()]
    };
    let numbers = number_places(&joined(&pieces));
    let is_one_each = numbers.len() == values.len();
    for (i, value) in values.into_iter().enumerate() {
        let is_number = if is_one_each {
            numbers[i]
        } else {
            !numbers.is_empty() && numbers.iter().all(|n| *n)
        };
        if !is_number {
            pieces.push(Piece::Value(value));
        }
    }
    Some(Text {
        pieces,
        how: "the `%` operator",
    })
}

/// For each place of a `%` text whether Python takes a number there only. The places of names
/// (`%(id)d`) count as numbers only when all of them are, for their order says nothing.
fn number_places(text: &str) -> Vec<bool> {
    let mut out = Vec::new();
    let mut is_named = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            continue;
        }
        if chars.peek() == Some(&'(') {
            is_named = true;
            chars.by_ref().find(|c| *c == ')');
        }
        let kind = chars.find(|c| !"-+ #.*0123456789".contains(*c));
        out.push(kind.is_some_and(|c| "diuoxXeEfFgG".contains(c)));
    }
    if is_named {
        let all = out.iter().all(|n| *n);
        out.iter_mut().for_each(|n| *n = all);
    }
    out
}

/// `x` in `"id": x`.
fn after_key(entry: &str) -> &str {
    let colon = top_level(entry).into_iter().find(|(_, c)| *c == ':');
    colon.map_or(entry, |(at, _)| entry[at + 1..].trim())
}

/// `"name.eq.{}".format(name)`
fn format_call(expr: &str) -> Option<Text> {
    const CALLS: [&str; 2] = [".format(", ".format_map("];
    let (at, call) = top_level(expr).into_iter().find_map(|(at, _)| {
        let call = CALLS.iter().find(|call| expr[at..].starts_with(**call))?;
        Some((at, *call))
    })?;
    let mut pieces = literals(without_outer_brackets(&expr[..at]))?.pieces;
    let open = at + call.len() - 1;
    if open + closing_bracket(&expr[open..])? + 1 != expr.len() {
        return None;
    }
    let args = split_top_level(&expr[open + 1..expr.len() - 1], ',');
    let args: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.is_empty())
        .collect();
    let mut next = 0;
    let text = joined(&pieces);
    for part in fields(&text) {
        let Part::Field(field) = part else {
            continue;
        };
        let name = field.split(['!', ':', '.', '[']).next().unwrap_or_default();
        let position = if name.trim().is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            name.trim().parse().ok()
        };
        // `{:d}` takes a number only.
        if is_number_format(split_field(&field).1) {
            continue;
        }
        let is_spread = args.iter().any(|arg| arg.starts_with('*'));
        let value = match position {
            _ if is_spread || call == ".format_map(" => None,
            Some(at) => args.get(at).copied(),
            None => args
                .iter()
                .filter_map(|arg| named_argument(arg))
                .find(|(key, _)| *key == name.trim())
                .map(|(_, value)| value),
        };
        match value {
            Some(value) => pieces.push(Piece::Value(value.to_string())),
            // Which one it is can't be told, so all of them count.
            None => pieces.extend(args.iter().map(|arg| {
                let value = named_argument(arg).map_or(*arg, |(_, value)| value);
                Piece::Value(value.trim_start_matches('*').to_string())
            })),
        }
    }
    Some(Text {
        pieces,
        how: "`.format(...)`",
    })
}

fn joined(pieces: &[Piece]) -> String {
    let texts = pieces.iter().map(|piece| match piece {
        Piece::Text(text) => text.as_str(),
        Piece::Value(_) => "",
    });
    texts.collect()
}

enum Part {
    Text(String),
    Field(String),
}

/// Cuts `a{b}c` into its parts. `{{` and `}}` are brackets of the text.
fn fields(text: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut fixed = String::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if text[at..].starts_with("{{") || text[at..].starts_with("}}") {
            fixed.push(c);
            at += 2;
        } else if c == '{' {
            let inside = &text[at + 1..];
            // A field that does not close is read to the end.
            let end = closing_brace(inside).unwrap_or(inside.len());
            out.push(Part::Text(std::mem::take(&mut fixed)));
            out.push(Part::Field(inside[..end].to_string()));
            at = (at + end + 2).min(text.len());
        } else {
            fixed.push(c);
            at += c.len_utf8();
        }
    }
    out.push(Part::Text(fixed));
    out
}

/// The expression and the format of a field: `price:.2f`, `name!r`, `name=`.
fn split_field(field: &str) -> (&str, &str) {
    let chars = top_level(field);
    let colon = chars
        .iter()
        .find(|(_, c)| *c == ':')
        .map_or(field.len(), |(at, _)| *at);
    let format = field.get(colon + 1..).unwrap_or_default();
    let mut expr = field[..colon].trim();
    for conversion in ["!r", "!s", "!a"] {
        expr = expr.strip_suffix(conversion).unwrap_or(expr);
    }
    let expr = expr.trim();
    let shown = expr
        .strip_suffix('=')
        .filter(|e| !e.ends_with(['=', '!', '<', '>']));
    (shown.unwrap_or(expr).trim(), format)
}

/// What a field of an f-string puts in, or `None` when only a number fits.
fn value_of(field: &str) -> Option<&str> {
    let (expr, format) = split_field(field);
    (!is_number_format(format)).then_some(expr)
}

/// Whether Python refuses a text for this format: `d`, `.2f`, `,`.
fn is_number_format(format: &str) -> bool {
    format
        .trim_end()
        .ends_with(|c| "dfFeEgGnbxXo%,_".contains(c))
}

/// The lines of a Python file without comments. A string that goes over several lines is no code:
/// its lines are left out, and [`LONG_TEXT`] stands where it starts.
pub(super) fn code_lines(content: &str) -> Vec<String> {
    let mut open: Option<&str> = None;
    content
        .lines()
        .map(|line| {
            let mut out = String::new();
            let mut at = 0;
            if let Some(marks) = open {
                let Some(end) = end_of_long_text(line, marks) else {
                    if marks.len() == 1 && !goes_on_below(line) {
                        open = None;
                    }
                    return out;
                };
                open = None;
                at = end;
            }
            while let Some(c) = line[at..].chars().next() {
                if c == '#' {
                    break;
                }
                if !matches!(c, '"' | '\'') {
                    out.push(c);
                    at += c.len_utf8();
                    continue;
                }
                let rest = &line[at..];
                let holds_values = super::text::opens_an_f_string(&line[..at]);
                let marks = ["\"\"\"", "'''", "\"", "'"]
                    .into_iter()
                    .find(|marks| rest.starts_with(marks));
                let end = match marks {
                    Some(long) if long.len() == 3 => triple_quoted(rest),
                    _ => string_end(rest, holds_values),
                };
                let is_long = marks.is_some_and(|marks| marks.len() == 3 || goes_on_below(rest));
                if end.is_none() && is_long {
                    open = marks;
                    out.push_str(LONG_TEXT);
                    break;
                }
                let end = end.unwrap_or(rest.len());
                out.push_str(&rest[..end]);
                at += end;
            }
            out
        })
        .collect()
}

/// Whether a string in single marks that has no end in `line` goes on in the next one: the line
/// ends with a backslash that is not escaped itself.
fn goes_on_below(line: &str) -> bool {
    let backslashes = line.chars().rev().take_while(|c| *c == '\\').count();
    backslashes % 2 == 1
}

/// Where a string that started above ends in `line`, past its marks.
fn end_of_long_text(line: &str, marks: &str) -> Option<usize> {
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        if c == '\\' {
            at += 1 + line[at + 1..].chars().next().map_or(0, char::len_utf8);
        } else if line[at..].starts_with(marks) {
            return Some(at + marks.len());
        } else {
            at += c.len_utf8();
        }
    }
    None
}
