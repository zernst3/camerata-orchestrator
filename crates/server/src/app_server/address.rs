//! An address as a list writes it, in one spelling.
//!
//! The agents copy an address in the way its framework writes it (`/:id`, `/{id}`, `/[id]`,
//! `/<int:id>`, `/${id}`). [`normal`] turns each into the one the lists keep: `{}` for one part
//! only known while the app runs, `{?}` for a segment that may be left out and `{*}` for
//! everything below. A spelling it does not know is an error with the reason, never a guess: an
//! address read wrongly would later be reported as missing.

/// One part only known while the app runs.
pub const ONE: &str = "{}";
/// A segment that may be left out.
pub const MAYBE: &str = "{?}";
/// Everything below: no segment, one or more.
pub const REST: &str = "{*}";

/// The longest address a list keeps. A real one is far below it.
const MAX_CHARS: usize = 300;

/// `written` in the one spelling: it starts with `/`, has no query, no fragment and no slash at
/// its end. The error says what is wrong with it, to follow "the address".
pub fn normal(written: &str) -> Result<String, String> {
    let written = written.trim();
    if written.chars().count() > MAX_CHARS {
        return Err(format!("is longer than {MAX_CHARS} characters"));
    }
    if written.contains("://") || written.starts_with("//") {
        return Err("holds its base; the base has a key of its own".to_string());
    }
    let chars: Vec<char> = written.chars().collect();
    let mut out = String::with_capacity(written.len() + 1);
    let mut at = 0;
    while at < chars.len() {
        let start = out.is_empty() || out.ends_with('/');
        let (text, next) = match chars[at] {
            '?' | '#' => break,
            '$' if chars.get(at + 1) == Some(&'{') => (ONE, closing(&chars, at + 1, '{', '}')?),
            '{' => {
                let end = closing(&chars, at, '{', '}')?;
                let inner: String = chars[at + 1..end - 1].iter().collect();
                (braces(inner.trim())?, end)
            }
            '[' => {
                let end = closing(&chars, at, '[', ']')?;
                let inner: String = chars[at + 1..end - 1].iter().collect();
                (if inner.contains("...") { REST } else { ONE }, end)
            }
            '<' => {
                let end = closing(&chars, at, '<', '>')?;
                let inner: String = chars[at + 1..end - 1].iter().collect();
                (
                    if inner.starts_with("path:") {
                        REST
                    } else {
                        ONE
                    },
                    end,
                )
            }
            ':' if chars.get(at + 1).is_some_and(|c| is_name(*c)) => named(&chars, at + 1)?,
            '*' => {
                let mut end = at + 1;
                while chars.get(end).is_some_and(|c| *c == '*' || is_name(*c)) {
                    end += 1;
                }
                (REST, end)
            }
            '(' | ')' | '|' | '^' | '\\' => {
                return Err("is a pattern this list has no word for".to_string());
            }
            c => {
                if start && c == '/' && out.ends_with('/') {
                    at += 1;
                    continue;
                }
                if out.is_empty() && c != '/' {
                    out.push('/');
                }
                out.push(c);
                at += 1;
                continue;
            }
        };
        if out.is_empty() {
            out.push('/');
        }
        out.push_str(text);
        at = next;
    }
    let mut segments = Vec::new();
    for segment in out.split('/').filter(|s| !s.is_empty() && *s != ".") {
        if segment == ".." {
            return Err("goes up a folder".to_string());
        }
        if segment != REST && segment.contains(REST) || segment != MAYBE && segment.contains(MAYBE)
        {
            return Err("is a pattern this list has no word for".to_string());
        }
        segments.push(decoded(segment).ok_or("holds a % sign that is no encoded character")?);
    }
    Ok(format!("/{}", segments.join("/")))
}

/// What a pair of braces with `inner` between them stands for.
fn braces(inner: &str) -> Result<&'static str, String> {
    Ok(match inner {
        "?" => MAYBE,
        _ if inner.starts_with('*') || inner.ends_with(":path") => REST,
        _ if inner.contains('/') => {
            return Err("is a pattern this list has no word for".to_string())
        }
        _ => ONE,
    })
}

/// `:name` with what may follow it: a pattern in brackets and `?`, `*` or `+`.
fn named(chars: &[char], start: usize) -> Result<(&'static str, usize), String> {
    let mut end = start;
    while chars.get(end).is_some_and(|c| is_name(*c)) {
        end += 1;
    }
    let mut below = false;
    if chars.get(end) == Some(&'(') {
        let close = closing(chars, end, '(', ')')?;
        below = chars[end + 1..close - 1] == ['.', '*'];
        end = close;
    }
    Ok(match chars.get(end) {
        // A `?` that starts a query is followed by a name; one that says "may be left out" ends
        // the segment.
        Some('?') if matches!(chars.get(end + 1), None | Some('/')) => (MAYBE, end + 1),
        Some('*' | '+') => (REST, end + 1),
        _ if below => (REST, end),
        _ => (ONE, end),
    })
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The place behind the bracket that closes the one at `open`.
fn closing(chars: &[char], open: usize, opens: char, closes: char) -> Result<usize, String> {
    let mut depth = 0usize;
    for (at, c) in chars.iter().enumerate().skip(open) {
        if *c == opens {
            depth += 1;
        } else if *c == closes {
            depth -= 1;
            if depth == 0 {
                return Ok(at + 1);
            }
        }
    }
    Err(format!("has a {opens} that is never closed"))
}

/// Percent-decoded text, or `None` when a `%` stands for no character.
fn decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = bytes.get(at + 1..at + 3)?;
            let value = |b: u8| {
                char::from(b)
                    .to_digit(16)
                    .and_then(|d| u8::try_from(d).ok())
            };
            out.push(value(hex[0])? * 16 + value(hex[1])?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The words of an address that the code shows, without the parts only known while the app runs.
pub fn words(address: &str) -> impl Iterator<Item = &str> {
    address
        .split(['/', '{', '}', '?', '*'])
        .flat_map(super::entries::words_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_a_parameter_is_one_spelling() {
        for (written, want) in [
            ("/api/tickets/{}", "/api/tickets/{}"),
            ("/api/tickets/:id", "/api/tickets/{}"),
            ("/api/tickets/:id(\\d+)/notes", "/api/tickets/{}/notes"),
            ("/api/tickets/{ticket_id}", "/api/tickets/{}"),
            ("/api/tickets/[id]", "/api/tickets/{}"),
            ("/api/tickets/<int:id>", "/api/tickets/{}"),
            ("/api/tickets/${encodeURIComponent(id)}", "/api/tickets/{}"),
            ("/api/tickets/${ids[`${kind}`]}/x", "/api/tickets/{}/x"),
            ("/report-:id.pdf", "/report-{}.pdf"),
            ("/tickets/:id?", "/tickets/{?}"),
            ("/tickets/{?}", "/tickets/{?}"),
            ("/files/*", "/files/{*}"),
            ("/files/*splat", "/files/{*}"),
            ("/files/{*}", "/files/{*}"),
            ("/files/{*path}", "/files/{*}"),
            ("/files/{name:path}", "/files/{*}"),
            ("/files/[...slug]", "/files/{*}"),
            ("/files/[[...slug]]", "/files/{*}"),
            ("/files/<path:name>", "/files/{*}"),
            ("/files/:rest(.*)", "/files/{*}"),
            ("/files/:rest+", "/files/{*}"),
        ] {
            assert_eq!(normal(written).as_deref(), Ok(want), "{written}");
        }
    }

    #[test]
    fn the_query_the_slash_at_the_end_and_a_missing_first_slash_do_not_count() {
        for (written, want) in [
            ("/api/tickets?status=open&page=${page}", "/api/tickets"),
            ("/api/tickets/:id?full=1", "/api/tickets/{}"),
            ("/api/tickets/#top", "/api/tickets"),
            ("/api/tickets/", "/api/tickets"),
            ("/api//tickets", "/api/tickets"),
            ("api/tickets", "/api/tickets"),
            (":id", "/{}"),
            ("/", "/"),
            ("", "/"),
            ("/caf%C3%A9", "/café"),
        ] {
            assert_eq!(normal(written).as_deref(), Ok(want), "{written}");
        }
    }

    #[test]
    fn an_address_that_cannot_be_read_says_why_and_is_never_guessed() {
        for (written, why) in [
            ("https://api.example.com/x", "holds its base"),
            ("//api.example.com/x", "holds its base"),
            ("/^\\/api$/", "pattern"),
            ("/(a|b)", "pattern"),
            ("/users{/:id}", "pattern"),
            ("/a/x-:id?", "pattern"),
            ("/a/${id", "never closed"),
            ("/a/:id(\\d+", "never closed"),
            ("/a/../b", "goes up"),
            ("/a/100%", "% sign"),
            ("/a/%zz", "% sign"),
            ("/a/%é", "% sign"),
        ] {
            let error = normal(written).expect_err(written);
            assert!(error.contains(why), "{written}: {error}");
        }
        assert!(normal(&"/x".repeat(200)).is_err());
    }

    #[test]
    fn reading_an_address_again_changes_nothing() {
        for written in ["/a/{}/b", "/a/{?}", "/a/{*}", "/", "/report-{}.pdf"] {
            let once = normal(written).unwrap();
            assert_eq!(normal(&once).as_deref(), Ok(once.as_str()), "{written}");
        }
    }

    #[test]
    fn the_words_are_what_stands_in_the_code() {
        let of = |a: &'static str| words(a).collect::<Vec<_>>();
        assert_eq!(of("/api/reset-password/{}"), ["api", "reset", "password"]);
        assert_eq!(of("/report-{}.pdf"), ["report", "pdf"]);
        assert_eq!(of("/{}"), Vec::<&str>::new());
    }
}
