//! Reads one expression of a line: where its strings end and what joins its parts.

/// The characters of `s` outside strings, templates and regular expressions, with their byte
/// offset. A string that does not end on the line hides the rest.
pub(crate) fn code_chars(s: &str) -> Vec<(usize, char)> {
    let mut out: Vec<(usize, char)> = Vec::new();
    let mut at = 0;
    while let Some(c) = s[at..].chars().next() {
        let opens_regex = c == '/'
            && out
                .iter()
                .rev()
                .find(|(_, p)| !p.is_whitespace())
                .is_none_or(|(_, p)| "(,=:[!&|?{;".contains(*p));
        let end = match c {
            '\'' | '"' | '`' => {
                let end = string_end(&s[at..], opens_an_f_string(&s[..at]));
                Some(end.unwrap_or(s.len() - at))
            }
            '/' if opens_regex => regex_end(&s[at..]),
            _ => None,
        };
        match end {
            Some(end) => at += end,
            None => {
                out.push((at, c));
                at += c.len_utf8();
            }
        }
    }
    out
}

/// Where the string or template that opens `s` ends, past its closing quote. A template whose
/// interpolations can't be told apart (a brace in a string inside one) ends at the next backtick.
fn literal_end(s: &str) -> Option<usize> {
    string_end(s, false)
}

/// The same, where the string may be an f-string of Python: a quote inside `{...}` does not end it.
pub(super) fn string_end(s: &str, holds_values: bool) -> Option<usize> {
    let quote = s.chars().next()?;
    let values = match quote {
        '`' => Some("${"),
        _ if holds_values => Some("{"),
        _ => None,
    };
    triple_quoted(s)
        .or_else(|| end_of(s, &quote.to_string(), values))
        .or_else(|| end_of(s, &quote.to_string(), None))
}

/// Where a string in three quotes ends that starts and ends in `s`.
pub(super) fn triple_quoted(s: &str) -> Option<usize> {
    ["\"\"\"", "'''"]
        .into_iter()
        .find(|marks| s.starts_with(marks))
        .and_then(|marks| end_of(s, marks, None))
}

/// Whether a string that starts right after `before` is an f-string: `f`, `rf` and the like stand
/// in front of it and belong to no longer name.
pub(super) fn opens_an_f_string(before: &str) -> bool {
    let letters = before
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .map(|c| c.to_ascii_lowercase())
        .collect::<String>();
    matches!(letters.as_str(), "f" | "rf" | "fr")
}

/// Where the string ends that starts and ends with `marks`. `values` opens a value in it.
fn end_of(s: &str, marks: &str, values: Option<&str>) -> Option<usize> {
    let mut at = marks.len();
    while let Some(c) = s[at..].chars().next() {
        if c == '\\' {
            at += 1 + s[at + 1..].chars().next().map_or(0, char::len_utf8);
        } else if s[at..].starts_with(marks) {
            return Some(at + marks.len());
        } else if values == Some("{") && s[at..].starts_with("{{") {
            at += 2;
        } else if let Some(open) = values.filter(|open| s[at..].starts_with(open)) {
            at += open.len() + 1 + closing_brace(&s[at + open.len()..])?;
        } else {
            at += c.len_utf8();
        }
    }
    None
}

fn regex_end(s: &str) -> Option<usize> {
    let mut in_class = false;
    let mut escaped = false;
    for (at, c) in s.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => in_class = true,
            ']' => in_class = false,
            '/' if !in_class => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// Where the `}` stands that closes an interpolation whose inside starts at `s`. Quotes are not
/// tracked: a regular expression may hold a single one, and reading past the end would hide the
/// values that follow.
pub(super) fn closing_brace(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (idx, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' if depth == 0 => return Some(idx),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The characters of `s` outside strings and outside every bracket.
pub(super) fn top_level(s: &str) -> Vec<(usize, char)> {
    let mut depth = 0i32;
    code_chars(s)
        .into_iter()
        .filter(|(_, c)| match c {
            '(' | '[' | '{' => {
                depth += 1;
                false
            }
            ')' | ']' | '}' => {
                depth -= 1;
                false
            }
            _ => depth == 0,
        })
        .collect()
}

/// `s` split at each `separator` outside strings and brackets.
pub(super) fn split_top_level(s: &str, separator: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (at, c) in top_level(s) {
        if c == separator {
            parts.push(s[start..at].trim().to_string());
            start = at + c.len_utf8();
        }
    }
    parts.push(s[start..].trim().to_string());
    parts
}

/// Whether `s` is one string or template and nothing else: `'%' + q + '%'` also starts and ends
/// with a quote.
fn is_one_quoted(s: &str) -> bool {
    s.starts_with(['\'', '"', '`']) && literal_end(s) == Some(s.len())
}

pub(super) fn is_template(s: &str) -> bool {
    s.starts_with('`') && is_one_quoted(s) && s.contains("${")
}

/// Whether `s` is a single string with no value in it, or a number.
pub(super) fn is_literal(s: &str) -> bool {
    let s = s.trim();
    if is_one_quoted(s) {
        return !is_template(s);
    }
    !s.is_empty()
        && s.chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || c == '.' || c == '_' || (i == 0 && c == '-'))
}

/// A part of a built string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Piece {
    /// Text that is written in the code.
    Text(String),
    /// An expression whose value goes into the string.
    Value(String),
}

/// The parts of a built string in their order.
pub(super) fn pieces(expr: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    for segment in split_top_level(expr.trim(), '+') {
        if is_literal(&segment) {
            let text = segment.trim_matches(['\'', '"', '`']);
            out.push(Piece::Text(text.to_string()));
            continue;
        }
        if !is_template(&segment) {
            out.push(Piece::Value(segment));
            continue;
        }
        let mut rest = &segment[1..segment.len() - 1];
        while let Some(open) = rest.find("${") {
            out.push(Piece::Text(rest[..open].to_string()));
            let inside = &rest[open + 2..];
            let end = closing_brace(inside).unwrap_or(inside.len());
            out.push(Piece::Value(inside[..end].trim().to_string()));
            rest = inside.get(end + 1..).unwrap_or_default();
        }
        out.push(Piece::Text(rest.to_string()));
    }
    out
}

/// The parts of a built string that are not literal text, each with the text in front of it.
pub(crate) fn operands(expr: &str) -> Vec<(String, String)> {
    values_with_the_text_before(pieces(expr))
}

pub(super) fn values_with_the_text_before(pieces: Vec<Piece>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut literal = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => literal.push_str(&text),
            Piece::Value(value) => out.push((value, std::mem::take(&mut literal))),
        }
    }
    out
}

/// Every value `expr` may have: both sides of `a || b`, of `c ? a : b` and of `a if c else b`.
pub(super) fn ways(expr: &str) -> Vec<String> {
    let expr = without_outer_brackets(expr);
    let chars = top_level(expr);
    let at = |i: usize| chars.get(i).map(|(_, c)| *c);
    // `c ? a : b`: the first `?` that is no `?.` or `??`, and the `:` that belongs to it.
    let question = (0..chars.len()).find(|&i| {
        at(i) == Some('?')
            && at(i + 1) != Some('?')
            && (i == 0 || at(i - 1) != Some('?'))
            && !expr[chars[i].0 + 1..].starts_with('.')
    });
    if let Some(q) = question {
        let mut open = 0;
        let colon = (q + 1..chars.len()).find(|&i| match at(i) {
            Some('?')
                if at(i + 1) != Some('?')
                    && at(i - 1) != Some('?')
                    && !expr[chars[i].0 + 1..].starts_with('.') =>
            {
                open += 1;
                false
            }
            Some(':') if open > 0 => {
                open -= 1;
                false
            }
            Some(':') => true,
            _ => false,
        });
        if let Some(colon) = colon {
            let mut out = ways(&expr[chars[q].0 + 1..chars[colon].0]);
            out.extend(ways(&expr[chars[colon].0 + 1..]));
            return out;
        }
    }
    let word = |w: &str| {
        chars
            .iter()
            .map(|(at, _)| *at)
            .find(|at| expr[*at..].starts_with(w))
    };
    if let (Some(i), Some(e)) = (word(" if "), word(" else ")) {
        if i < e {
            let mut out = ways(&expr[..i]);
            out.extend(ways(&expr[e + 6..]));
            return out;
        }
    }
    for (operator, keeps_left) in [
        ("||", true),
        ("??", true),
        (" or ", true),
        ("&&", false),
        (" and ", false),
    ] {
        if let Some(i) = word(operator) {
            let mut out = ways(&expr[i + operator.len()..]);
            if keeps_left {
                out.extend(ways(&expr[..i]));
            }
            return out;
        }
    }
    let value = word(" as ").map_or(expr, |at| &expr[..at]);
    // `id!` only tells the compiler that there is a value.
    vec![value.trim().trim_end_matches('!').to_string()]
}

/// `(a + b)` is `a + b`.
pub(super) fn without_outer_brackets(s: &str) -> &str {
    let mut s = s.trim();
    while s.starts_with('(') && closing_bracket(s) == Some(s.len() - 1) {
        s = s[1..s.len() - 1].trim();
    }
    s
}

/// Whether `s` opens a bracket that it does not close.
pub(super) fn leaves_a_bracket_open(s: &str) -> bool {
    let of = |brackets: [char; 3]| {
        let chars = code_chars(s).into_iter();
        chars.filter(|(_, c)| brackets.contains(c)).count()
    };
    of(['(', '[', '{']) > of([')', ']', '}'])
}

/// Where the bracket that opens `s` closes, outside strings.
pub(crate) fn closing_bracket(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (at, c) in code_chars(s) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_string_is_a_literal() {
        for s in ["'a'", "\"a b\"", "`a`", "'it\\'s'", "12", "-1.5", "\"'\""] {
            assert!(is_literal(s), "{s}");
        }
        for s in [
            "'%' + q + '%'",
            "\"%\" + q + \"%\"",
            "`a` + q + `b`",
            "`a${q}`",
            "'a' == x ? q : 'b'",
            "'a' || q || 'b'",
            "",
            "q",
        ] {
            assert!(!is_literal(s), "{s}");
        }
    }

    #[test]
    fn every_value_an_expression_may_have_is_listed() {
        assert_eq!(ways("a || b"), ["b", "a"]);
        assert_eq!(ways("(c ? a : b)"), ["a", "b"]);
        assert_eq!(ways("c ? a : d ? e : f"), ["a", "e", "f"]);
        assert_eq!(ways("a?.b ?? 'x || y'"), ["'x || y'", "a?.b"]);
        assert_eq!(ways("a if c else b"), ["a", "b"]);
        assert_eq!(ways("ok && a"), ["a"]);
        assert_eq!(
            ways("q.replace(/[\\\"]/g, '') + r"),
            ["q.replace(/[\\\"]/g, '') + r"]
        );
    }
}
