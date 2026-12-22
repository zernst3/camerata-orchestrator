//! Reads one expression of a line: where its strings end and what joins its parts.

/// The characters of `s` outside strings, templates and regular expressions, with their byte
/// offset. A string that does not end on the line hides the rest.
pub(super) fn code_chars(s: &str) -> Vec<(usize, char)> {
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
            '\'' | '"' | '`' => Some(literal_end(&s[at..]).unwrap_or(s.len() - at)),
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
    let quote = s.chars().next()?;
    end_of(s, quote, quote == '`').or_else(|| end_of(s, quote, false))
}

fn end_of(s: &str, quote: char, reads_values: bool) -> Option<usize> {
    let mut at = 1;
    while let Some(c) = s[at..].chars().next() {
        if c == '\\' {
            at += 1 + s[at + 1..].chars().next().map_or(0, char::len_utf8);
        } else if c == quote {
            return Some(at + 1);
        } else if reads_values && s[at..].starts_with("${") {
            at += 3 + closing_brace(&s[at + 2..])?;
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
fn closing_brace(s: &str) -> Option<usize> {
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
fn top_level(s: &str) -> Vec<(usize, char)> {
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

/// The parts of a built string that are not literal text, each with the text in front of it.
pub(super) fn operands(expr: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut literal = String::new();
    for segment in split_top_level(expr.trim(), '+') {
        if is_literal(&segment) {
            literal.push_str(segment.trim_matches(['\'', '"', '`']));
            continue;
        }
        if !is_template(&segment) {
            out.push((segment, std::mem::take(&mut literal)));
            continue;
        }
        let mut rest = &segment[1..segment.len() - 1];
        while let Some(open) = rest.find("${") {
            literal.push_str(&rest[..open]);
            let inside = &rest[open + 2..];
            let end = closing_brace(inside).unwrap_or(inside.len());
            out.push((
                inside[..end].trim().to_string(),
                std::mem::take(&mut literal),
            ));
            rest = inside.get(end + 1..).unwrap_or_default();
        }
        literal.push_str(rest);
    }
    out
}

/// One value that an expression may have.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Way {
    pub(super) value: String,
    /// The condition it depends on, and whether the condition holds then.
    pub(super) condition: Option<(String, bool)>,
}

/// Every value `expr` may have: both sides of `a || b`, of `c ? a : b` and of `a if c else b`.
pub(super) fn ways(expr: &str) -> Vec<Way> {
    let expr = without_outer_brackets(expr);
    let chars = top_level(expr);
    let at = |i: usize| chars.get(i).map(|(_, c)| *c);
    let plain = |value: &str| Way {
        value: value.trim().to_string(),
        condition: None,
    };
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
            let condition = &expr[..chars[q].0];
            return branches(
                condition,
                &expr[chars[q].0 + 1..chars[colon].0],
                &expr[chars[colon].0 + 1..],
            );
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
            return branches(&expr[i + 4..e], &expr[..i], &expr[e + 6..]);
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
    vec![plain(expr.split(" as ").next().unwrap_or(expr))]
}

fn branches(condition: &str, yes: &str, no: &str) -> Vec<Way> {
    let mut out = Vec::new();
    for (branch, holds) in [(yes, true), (no, false)] {
        out.extend(ways(branch).into_iter().map(|way| {
            Way {
                condition: way
                    .condition
                    .or_else(|| Some((condition.trim().to_string(), holds))),
                ..way
            }
        }));
    }
    out
}

/// `(a + b)` is `a + b`.
fn without_outer_brackets(s: &str) -> &str {
    let mut s = s.trim();
    while s.starts_with('(') && closing_bracket(s) == Some(s.len() - 1) {
        s = s[1..s.len() - 1].trim();
    }
    s
}

/// Where the bracket that opens `s` closes, outside strings.
pub(super) fn closing_bracket(s: &str) -> Option<usize> {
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
        let values = |s: &str| -> Vec<String> { ways(s).into_iter().map(|w| w.value).collect() };
        assert_eq!(values("a || b"), ["b", "a"]);
        assert_eq!(values("(c ? a : b)"), ["a", "b"]);
        assert_eq!(values("c ? a : d ? e : f"), ["a", "e", "f"]);
        assert_eq!(values("a?.b ?? 'x || y'"), ["'x || y'", "a?.b"]);
        assert_eq!(values("a if c else b"), ["a", "b"]);
        assert_eq!(values("ok && a"), ["a"]);
        assert_eq!(
            values("q.replace(/[\\\"]/g, '') + r"),
            ["q.replace(/[\\\"]/g, '') + r"]
        );
    }
}
