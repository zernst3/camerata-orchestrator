//! JSON with `//` and `/* */` comments and trailing commas (JSONC), which `tsc --init` writes
//! and `tsc` reads (#1066).
//!
//! [`strip_jsonc`] removes the comments and the commas that close a list or an object and
//! leaves every string as written, so a `//` or a `/*` inside a string (`"http://..."`,
//! `"src/**/*"`) is text, never a comment. It does not repair anything else: what it returns
//! still has to parse as JSON, and a file that does not is not read.

/// `text` without its `//` and `/* */` comments and the commas that close a list or an object,
/// strings left as written. `None` when a block comment never closes: `tsc` rejects the file,
/// and the rest of it is not guessed at.
pub(crate) fn strip_jsonc(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(s) = chars.next() {
                    out.push(s);
                    match s {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                for s in chars.by_ref() {
                    if s == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                let mut closed = false;
                for s in chars.by_ref() {
                    if prev == '*' && s == '/' {
                        closed = true;
                        break;
                    }
                    prev = s;
                }
                if !closed {
                    return None;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    // A comma whose next non-blank character closes a list or an object is dropped. The
    // comments are gone, so the only text left to skip is strings.
    let mut cleaned = String::with_capacity(out.len());
    let mut in_string = false;
    let mut escaped = false;
    let chars: Vec<char> = out.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            cleaned.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        let closes = c == ','
            && chars[i + 1..]
                .iter()
                .find(|n| !n.is_whitespace())
                .is_some_and(|n| *n == '}' || *n == ']');
        if !closes {
            cleaned.push(c);
        }
    }
    Some(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> Option<serde_json::Value> {
        serde_json::from_str(&strip_jsonc(text)?).ok()
    }

    #[test]
    fn a_line_comment_is_removed() {
        assert_eq!(
            value("{\n  // a note\n  \"a\": 1 // another\n}"),
            Some(serde_json::json!({"a": 1}))
        );
    }

    #[test]
    fn a_block_comment_is_removed_and_separates_tokens() {
        assert_eq!(
            value("{/* one\n two */\"a\":/* x */1}"),
            Some(serde_json::json!({"a": 1}))
        );
    }

    #[test]
    fn a_trailing_comma_in_an_object_and_in_a_list_is_removed() {
        assert_eq!(
            value("{\"a\": [1, 2, ], \"b\": {\"c\": 3,},}"),
            Some(serde_json::json!({"a": [1, 2], "b": {"c": 3}}))
        );
    }

    #[test]
    fn a_comment_marker_in_a_string_is_text() {
        assert_eq!(
            value("{\"u\": \"http://x.test/a\", \"g\": \"src/**/*\", \"q\": \"a\\\"//b\", \"c\": \"x,]\",}"),
            Some(serde_json::json!({
                "u": "http://x.test/a", "g": "src/**/*", "q": "a\"//b", "c": "x,]"
            }))
        );
    }

    #[test]
    fn plain_json_is_unchanged() {
        let plain = "{\"a\": [1, {\"b\": \"//\"}], \"c\": null}";
        assert_eq!(strip_jsonc(plain).as_deref(), Some(plain));
    }

    #[test]
    fn a_block_comment_that_never_closes_is_not_read() {
        assert_eq!(strip_jsonc("{\"a\": 1} /* open"), None);
        assert_eq!(strip_jsonc("{\"a\": 1} /* open *"), None);
    }

    #[test]
    fn a_line_comment_at_the_end_of_the_text_is_removed() {
        assert_eq!(
            value("{\"a\": 1} // the end"),
            Some(serde_json::json!({"a": 1}))
        );
    }

    #[test]
    fn what_is_still_not_json_stays_not_json() {
        assert_eq!(value("{\"a\": // note\n"), None);
        assert_eq!(value("{ not valid json !!"), None);
        // A comma that does not close anything is not dropped.
        assert_eq!(value("{\"a\": 1,, \"b\": 2}"), None);
    }
}
