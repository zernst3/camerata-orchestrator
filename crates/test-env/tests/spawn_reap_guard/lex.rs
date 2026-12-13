//! Masking: the source with every comment and every string or char literal body blanked out.
//!
//! The guard reads code, never prose. A `Command::new(` inside a doc comment, or a `{` inside a
//! format string, must not count as code: the first would invent a spawn site, the second would
//! throw off the brace matching that decides where a test module ends. Masking keeps every byte
//! offset (and so every line number) where it was: blanked bytes become spaces, newlines stay.

/// `source` with comment text and literal contents replaced by spaces. Delimiters of string
/// literals (the quotes) are kept so a reader can still find the literal and read its original
/// text from `source` at the same offsets.
pub fn mask(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if rest.starts_with(b"//") {
            let end = find_byte(bytes, i, b'\n').unwrap_or(bytes.len());
            blank(&mut out, i, end);
            i = end;
        } else if rest.starts_with(b"/*") {
            let end = block_comment_end(bytes, i);
            blank(&mut out, i, end);
            i = end;
        } else if let Some((open, hashes)) = raw_string_start(bytes, i) {
            let end = raw_string_end(bytes, open + 1, hashes);
            blank(&mut out, open + 1, end.saturating_sub(1 + hashes));
            i = end;
        } else if bytes[i] == b'"' {
            let end = quoted_end(bytes, i + 1, b'"');
            blank(&mut out, i + 1, end.saturating_sub(1));
            i = end;
        } else if bytes[i] == b'\'' {
            match char_literal_end(source, i) {
                Some(end) => {
                    blank(&mut out, i + 1, end - 1);
                    i = end;
                }
                // A lifetime or a loop label: code, left as it is.
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    // Only whole UTF-8 sequences were blanked (each literal or comment starts and ends on an
    // ASCII delimiter), so the result is still valid UTF-8.
    String::from_utf8(out).unwrap_or_default()
}

fn blank(out: &mut [u8], start: usize, end: usize) {
    for byte in out.iter_mut().take(end).skip(start) {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
}

fn find_byte(bytes: &[u8], from: usize, wanted: u8) -> Option<usize> {
    bytes[from..]
        .iter()
        .position(|b| *b == wanted)
        .map(|p| from + p)
}

/// The offset just past a (possibly nested) block comment starting at `start`.
fn block_comment_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// The offset just past a `"`-delimited body whose opening quote ends at `from`, honouring
/// backslash escapes.
fn quoted_end(bytes: &[u8], from: usize, quote: u8) -> usize {
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// `Some((offset of the opening quote, number of #))` when a raw string (`r"`, `r#"`, `br"`,
/// `cr"`) starts at `i`. The prefix letter must not continue an identifier (`for"` is not one).
fn raw_string_start(bytes: &[u8], i: usize) -> Option<(usize, usize)> {
    let mut j = i;
    if matches!(bytes[j], b'b' | b'c') && bytes.get(j + 1) == Some(&b'r') {
        j += 1;
    }
    if bytes[j] != b'r' {
        return None;
    }
    if i > 0 && is_ident_byte(bytes[i - 1]) {
        return None;
    }
    let mut k = j + 1;
    while bytes.get(k) == Some(&b'#') {
        k += 1;
    }
    (bytes.get(k) == Some(&b'"')).then_some((k, k - j - 1))
}

/// The offset just past a raw string body starting at `from` that closes with `"` and `hashes`
/// `#` signs.
fn raw_string_end(bytes: &[u8], from: usize, hashes: usize) -> usize {
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'"' && bytes[i + 1..].iter().take(hashes).all(|b| *b == b'#') {
            let end = i + 1 + hashes;
            if end <= bytes.len() {
                return end;
            }
        }
        i += 1;
    }
    bytes.len()
}

/// The offset just past a char literal (`'x'`, `'\n'`, `'\u{1F600}'`, `b'x'`) starting at the
/// quote at `i`, or `None` when the quote opens a lifetime or a label instead.
fn char_literal_end(source: &str, i: usize) -> Option<usize> {
    let after = &source[i + 1..];
    let mut chars = after.char_indices();
    let (_, first) = chars.next()?;
    if first == '\\' {
        // Skip the backslash and the (ASCII) escaped character, so `'\''` closes on its last
        // quote; `'\u{..}'` then runs to its closing quote.
        let close = after.get(2..)?.find('\'')?;
        return Some(i + 1 + 2 + close + 1);
    }
    let (next_at, next) = chars.next()?;
    (next == '\'').then_some(i + 1 + next_at + 1)
}

pub fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::mask;

    #[test]
    fn comments_and_literals_are_blanked_with_offsets_kept() {
        let src = "let a = \"Command::new(\"; // Command::new(x)\nlet b = 1; /* { */ let c = '{';";
        let masked = mask(src);
        assert_eq!(masked.len(), src.len());
        assert!(!masked.contains("Command::new("), "{masked}");
        assert!(!masked.contains('{'), "{masked}");
        assert_eq!(masked.matches('\n').count(), 1);
        assert!(masked.contains("let b = 1;"));
    }

    #[test]
    fn raw_strings_nested_comments_and_lifetimes() {
        let src = "r#\"a \" { b\"# /* x /* y */ { */ fn f<'a>(x: &'a str) {}";
        let masked = mask(src);
        assert_eq!(masked.matches('{').count(), 1, "{masked}");
        assert!(masked.contains("fn f<'a>(x: &'a str) {}"), "{masked}");
    }

    #[test]
    fn escaped_quotes_stay_inside_the_literal() {
        let masked = mask(r#"let s = "a \" { b"; let t = '\''; fn g() {}"#);
        assert_eq!(masked.matches('{').count(), 1, "{masked}");
    }
}
