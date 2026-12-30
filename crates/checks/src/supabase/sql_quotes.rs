//! Where a quoted text ends in SQL: the one reading of quotes the three function rules share.
//!
//! PostgreSQL has four forms, and what stands inside each is text and never code:
//!
//! - `'...'`, in which `''` is a quote and a backslash is an ordinary character,
//! - `E'...'`, in which a backslash also escapes the next character,
//! - `"..."`, a quoted name, in which `""` is a quote,
//! - `$$...$$` and `$tag$...$tag$`, in which nothing is special until the same mark returns.
//!
//! Works on `char`s and on the bytes of a `str` alike, because every mark is ASCII. Never panics.
//! A text that is never closed runs to the end, as in [`super::splitter`].

use super::splitter::parse_dollar_tag;

fn is(c: impl Into<u32>, ascii: char) -> bool {
    c.into() == ascii as u32
}

/// Part of a name: a letter, a digit, `_` or anything outside ASCII.
fn in_name(c: impl Into<u32>) -> bool {
    let c = c.into();
    c >= 128 || char::from_u32(c).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The index just past the quoted text or name that opens at `at`, or `None` when none does.
pub(crate) fn quoted_end<T: Copy + Into<u32>>(text: &[T], at: usize) -> Option<usize> {
    let open = *text.get(at)?;
    if is(open, '$') {
        return dollar_quoted_end(text, at);
    }
    if !is(open, '\'') && !is(open, '"') {
        return None;
    }
    let escapes = is(open, '\'')
        && at > 0
        && (is(text[at - 1], 'e') || is(text[at - 1], 'E'))
        && (at == 1 || !(in_name(text[at - 2]) || is(text[at - 2], '$')));
    let mut i = at + 1;
    while i < text.len() {
        if escapes && is(text[i], '\\') {
            i += 2;
        } else if text[i].into() != open.into() {
            i += 1;
        } else if text.get(i + 1).is_some_and(|&c| c.into() == open.into()) {
            i += 2;
        } else {
            return Some(i + 1);
        }
    }
    Some(text.len())
}

fn dollar_quoted_end<T: Copy + Into<u32>>(text: &[T], at: usize) -> Option<usize> {
    // `a$b$` is one name.
    if at > 0 && in_name(text[at - 1]) {
        return None;
    }
    let tag = text[at + 1..].iter().take_while(|&&c| in_name(c)).count();
    let mark: Vec<char> = text[at..text.len().min(at + tag + 2)]
        .iter()
        .filter_map(|&c| char::from_u32(c.into()))
        .collect();
    let (_, length) = parse_dollar_tag(&mark, 0)?;
    let inside = at + length;
    let closing = text[inside..]
        .windows(length)
        .position(|w| w.iter().zip(&mark).all(|(&c, &m)| is(c, m)));
    Some(closing.map_or(text.len(), |i| inside + i + length))
}

/// The index of the `)` that closes the `(` at `open`, quotes and nesting respected.
pub(super) fn closing_paren<T: Copy + Into<u32>>(text: &[T], open: usize) -> Option<usize> {
    if !is(*text.get(open)?, '(') {
        return None;
    }
    let mut depth = 0i32;
    let mut i = open;
    while i < text.len() {
        if let Some(end) = quoted_end(text, i) {
            i = end;
            continue;
        }
        if is(text[i], '(') {
            depth += 1;
        } else if is(text[i], ')') {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Every character of `text` that is code, with its byte index. A quoted text gives its opening
/// quote alone, so it still ends the word before it.
pub(super) fn code_chars(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut resume = 0;
    text.char_indices().filter(move |&(i, _)| {
        if i < resume {
            return false;
        }
        if let Some(end) = quoted_end(text.as_bytes(), i) {
            resume = end;
        }
        true
    })
}

/// The index after the block comment that opens at `i`, `None` when nothing closes it. PostgreSQL
/// lets comments nest. Other databases don't, and there the inner `/*` has no end of its own: from
/// the first one on that stays open, `nests` is off and a comment ends at the next `*/`.
pub(super) fn block_comment_end(chars: &[char], i: usize, nests: &mut bool) -> Option<usize> {
    let mut depth = 0usize;
    let mut first = None;
    let mut at = i;
    while at + 1 < chars.len() {
        match (chars[at], chars[at + 1]) {
            ('/', '*') => depth += 1,
            ('*', '/') => {
                depth -= 1;
                first = first.or(Some(at + 2));
                if depth == 0 || !*nests {
                    return Some(at + 2);
                }
            }
            _ => {
                at += 1;
                continue;
            }
        }
        at += 2;
    }
    *nests = false;
    first
}

/// `body` without its `--` line comments and `/* */` block comments. Quoted text is
/// kept as it is. The one exception is dollar-quoted text, which often holds SQL of its own: the
/// comments in it go too, and none of them can reach past its closing mark.
pub(crate) fn strip_sql_comments(body: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    strip_into(&chars, true, &mut out);
    out
}

fn strip_into(chars: &[char], open_dollar_quotes: bool, out: &mut String) {
    let mut i = 0usize;
    let mut nests = true;
    while i < chars.len() {
        if let Some(end) = quoted_end(chars, i) {
            let text = &chars[i..end];
            match parse_dollar_tag(text, 0).filter(|_| open_dollar_quotes) {
                // One level only, so that deep nesting costs nothing.
                Some((_, mark)) if text.len() >= 2 * mark => {
                    out.extend(&text[..mark]);
                    strip_into(&text[mark..text.len() - mark], false, out);
                    out.extend(&text[text.len() - mark..]);
                }
                _ => out.extend(text),
            }
            i = end;
        } else if chars[i] == '-' && chars.get(i + 1) == Some(&'-') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            i = block_comment_end(chars, i, &mut nests).unwrap_or(chars.len());
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_ends_where_postgres_ends_it() {
        for (sql, left) in [
            ("a /* b */ c", "a  c"),
            ("a /* b /* c */ d */ e", "a  e"),
            ("a /* /* b */ /* c */ */ d", "a  d"),
            ("a /*/ b */ c", "a  c"),
            ("a /* b", "a "),
            // A database whose comments don't nest: the inner opening is only text.
            ("a /* b /* c */ d", "a  d"),
            ("a /* b /* c */ d /* e */ f", "a  d  f"),
            ("a '/*' /* b */ c", "a '/*'  c"),
            ("$$ /* a /* b */ c */ d $$ e", "$$  d $$ e"),
        ] {
            assert_eq!(strip_sql_comments(sql), left, "{sql}");
        }
        // Each opening is looked for once and not once for every one before it.
        let many = "/* /* */ ".repeat(200_000);
        assert_eq!(strip_sql_comments(&many).trim(), "");
    }

    #[test]
    fn a_quoted_text_ends_where_postgres_ends_it() {
        for (text, at, quoted) in [
            ("'a' b", 0, "'a'"),
            ("'it''s' b", 0, "'it''s'"),
            (r"'a\' b", 0, r"'a\'"),
            (r"E'a\' b' c", 1, r"'a\' b'"),
            (r"E'a\\' c", 1, r"'a\\'"),
            (r"type'a\' b", 4, r"'a\'"),
            (r#""a""b" c"#, 0, r#""a""b""#),
            ("$$a$$ b", 0, "$$a$$"),
            ("$q$a $$ 'b $x$ $q$ c", 0, "$q$a $$ 'b $x$ $q$"),
            ("$q$a", 0, "$q$a"),
            ("'a", 0, "'a"),
            (r"E'a\", 1, r"'a\"),
            ("$q$é$q$ b", 0, "$q$é$q$"),
        ] {
            let end = quoted_end(text.as_bytes(), at).unwrap();
            assert_eq!(&text[at..end], quoted, "{text}");
            let chars: Vec<char> = text.chars().collect();
            let end = quoted_end(&chars, at).unwrap();
            assert_eq!(chars[at..end].iter().collect::<String>(), quoted, "{text}");
        }
        for (text, at) in [("$1 $2", 0), ("a$b$c", 1), ("abc", 0), ("$", 0), ("", 0)] {
            assert_eq!(quoted_end(text.as_bytes(), at), None, "{text}");
        }
    }

    #[test]
    fn comments_go_and_quoted_text_stays() {
        for (body, left) in [
            ("a -- b\nc", "a \nc"),
            ("a /* b */ c", "a  c"),
            ("'-- a' b -- c", "'-- a' b "),
            (r"E'\' -- a' b -- c", r"E'\' -- a' b "),
            ("$q$a -- b $q$ || c", "$q$a $q$ || c"),
            ("$q$it's$q$ -- c\nd", "$q$it's$q$ \nd"),
            ("$q$a /* b $q$ || c", "$q$a $q$ || c"),
            ("$q$a", "$q$a"),
        ] {
            assert_eq!(strip_sql_comments(body), left, "{body}");
        }
    }

    #[test]
    fn deep_nesting_and_open_quotes_do_not_panic() {
        let deep: String = (0..20_000).map(|i| format!("$a{i}$ ")).collect();
        assert!(!strip_sql_comments(&deep).is_empty());
        for text in ["$", "$$", "$q", "E'\\", "''", "\"", "(", "('", "/*", "--"] {
            strip_sql_comments(text);
            closing_paren(text.as_bytes(), 0);
            assert!(code_chars(text).count() <= text.len());
        }
    }
}
