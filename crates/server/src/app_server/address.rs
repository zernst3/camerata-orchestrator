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
        let c = chars[at];
        let start = out.is_empty() || out.ends_with('/');
        let inside = |open: usize, opens, closes| -> Result<(String, usize), String> {
            let end = closing(&chars, open, opens, closes)?;
            Ok((chars[open + 1..end - 1].iter().collect(), end))
        };
        let (text, next) = match c {
            '$' | '#' if chars.get(at + 1) == Some(&'{') => (ONE, inside(at + 1, '{', '}')?.1),
            '?' | '#' => break,
            '$' => dollar(&chars, at, start)?,
            '{' => {
                let (inner, end) = inside(at, '{', '}')?;
                (braces(inner.trim())?, end)
            }
            '[' => {
                let (inner, end) = inside(at, '[', ']')?;
                (square(inner.trim())?, end)
            }
            '<' => {
                let (inner, end) = inside(at, '<', '>')?;
                (angle(inner.trim())?, end)
            }
            ':' => {
                // `/orders/7:cancel` names an action, and `{id}:cancel` does too.
                let behind_a_word = out.ends_with(|c: char| c.is_alphanumeric() || c == '}');
                if behind_a_word || !chars.get(at + 1).is_some_and(|c| is_name(*c)) {
                    return Err(NO_WORD.to_string());
                }
                named(&chars, at + 1)?
            }
            '*' => {
                let mut end = at + 1;
                while chars.get(end).is_some_and(|c| *c == '*' || is_name(*c)) {
                    end += 1;
                }
                (REST, end)
            }
            '(' | ')' | '|' | '^' | '\\' | '}' | ']' | '>' => return Err(NO_WORD.to_string()),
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
        if out.is_empty() && !text.starts_with('/') {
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
            return Err(NO_WORD.to_string());
        }
        segments.push(decoded(segment).ok_or("holds a % sign that is no encoded character")?);
    }
    Ok(format!("/{}", segments.join("/")))
}

const NO_WORD: &str = "is a pattern this list has no word for";
/// The same two as a group that brings its own slash.
const SLASH_MAYBE: &str = "/{?}";
const SLASH_REST: &str = "/{*}";

type Read = Result<&'static str, String>;

/// What a pair of braces with `inner` between them stands for.
fn braces(inner: &str) -> Read {
    match inner {
        "" => return Ok(ONE),
        "?" => return Ok(MAYBE),
        _ => {}
    }
    // `{/:id}`, a group that may be left out.
    if let Some(group) = inner.strip_prefix('/') {
        return match group.split_at_checked(1) {
            Some((":", name)) if all_name(name) => Ok(SLASH_MAYBE),
            Some(("*", name)) if all_name(name) => Ok(SLASH_REST),
            _ => Err(NO_WORD.to_string()),
        };
    }
    if let Some(name) = inner.strip_prefix('*') {
        let name = name.trim_start_matches('*');
        return if name.is_empty() || all_name(name) {
            Ok(REST)
        } else {
            Err(NO_WORD.to_string())
        };
    }
    let end = inner
        .find(|c: char| !(is_name(c) || c == '.' || c == '-'))
        .unwrap_or(inner.len());
    let (name, behind) = inner.split_at(end);
    if name.is_empty() {
        return Err(NO_WORD.to_string());
    }
    let known = |limit: &str| limit.is_empty() || limit.strip_prefix(':').is_some_and(is_kind);
    let (behind, may_miss) = match behind.strip_suffix('?') {
        // In a pattern a last `?` may belong to the pattern (`[0-9]?`).
        Some(short) if known(short) => (short, true),
        _ => (behind, false),
    };
    // `{page=1}` and `{page:int=1}` have a value of their own.
    let (behind, may_miss) = match behind.split_once('=') {
        Some((short, _)) if known(short) => (short, true),
        _ => (behind, may_miss),
    };
    let read = match behind.strip_prefix(':') {
        None if behind.is_empty() => ONE,
        None => return Err(NO_WORD.to_string()),
        Some(limit) => limited(limit.trim())?,
    };
    Ok(if may_miss && read == ONE { MAYBE } else { read })
}

/// A parameter whose value is limited by `limit`: a kind with a name or a pattern.
fn limited(limit: &str) -> Read {
    if let Some(read) = kind_of(limit) {
        return Ok(read);
    }
    match limit {
        ".*" | ".+" | "**" | "*" => return Ok(REST),
        _ => {}
    }
    // A name this build does not know may stand for anything.
    if all_name(limit) || !never_a_slash(limit) {
        return Err(NO_WORD.to_string());
    }
    let empty = regex::Regex::new(&format!("^(?:{limit})$"))
        .map_err(|_| NO_WORD.to_string())?
        .is_match("");
    Ok(if empty { MAYBE } else { ONE })
}

/// The kinds frameworks give a name, also several (`int:min(1)`).
fn kind_of(limit: &str) -> Option<&'static str> {
    const ONE_VALUE: &[&str] = &[
        "alpha",
        "bool",
        "boolean",
        "datetime",
        "decimal",
        "double",
        "float",
        "guid",
        "hex",
        "i32",
        "i64",
        "int",
        "integer",
        "long",
        "max",
        "maxlength",
        "length",
        "min",
        "minlength",
        "number",
        "range",
        "slug",
        "str",
        "string",
        "u32",
        "u64",
        "ulid",
        "uuid",
    ];
    if limit == "path" {
        return Some(REST);
    }
    limit
        .split(':')
        .all(|kind| {
            let (name, values) = kind.split_once('(').unwrap_or((kind, ")"));
            ONE_VALUE.contains(&name)
                && values.strip_suffix(')').is_some_and(|v| {
                    v.chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-' | ' '))
                })
        })
        .then_some(ONE)
}

fn is_kind(limit: &str) -> bool {
    kind_of(limit).is_some()
}

/// Whether a pattern shows that its value holds no slash. In doubt it may.
fn never_a_slash(pattern: &str) -> bool {
    let mut chars = pattern.chars();
    // Inside `[...]`: whether it began with `^`, and whether it names the slash.
    let mut class: Option<(bool, bool)> = None;
    while let Some(c) = chars.next() {
        match (c, &mut class) {
            ('\\', class) => match (chars.next(), class) {
                (Some('d' | 'w' | '-' | '.' | '_'), _) => {}
                (Some('/'), Some((true, slash))) => *slash = true,
                _ => return false,
            },
            ('[', None) => {
                let rest = chars.as_str();
                let not = rest.starts_with('^');
                if not {
                    chars.next();
                }
                class = Some((not, false));
            }
            (']', Some((not, slash))) => {
                if *not && !*slash {
                    return false;
                }
                class = None;
            }
            ('/', Some((true, slash))) => *slash = true,
            ('/', _) | ('.', None) => return false,
            _ => {}
        }
    }
    class.is_none()
}

/// What stands between square brackets: a folder's name (`[id]`), or a part that may be left out
/// (`[/{id}]`).
fn square(inner: &str) -> Read {
    if let Some(part) = inner.strip_prefix('/') {
        let read = part
            .strip_prefix('{')
            .and_then(|p| p.strip_suffix('}'))
            .filter(|p| !p.contains(['{', '}', '[']) || p.contains(':'))
            .map(braces);
        return match read {
            Some(Ok(ONE | MAYBE)) => Ok(SLASH_MAYBE),
            Some(Ok(REST)) => Ok(SLASH_REST),
            _ => Err(NO_WORD.to_string()),
        };
    }
    let (inner, may_miss) = match inner.strip_prefix('[').and_then(|i| i.strip_suffix(']')) {
        Some(inner) => (inner, true),
        None => (inner, false),
    };
    let (inner, below) = match inner.strip_prefix("...") {
        Some(inner) => (inner, true),
        None => (inner, false),
    };
    // `[id=integer]` names what checks the value.
    let (name, check) = inner.split_once('=').unwrap_or((inner, "x"));
    // These three stand for the name of the class, which another line shows.
    let of_the_class = matches!(name, "controller" | "action" | "area");
    if name.is_empty() || !all_name(name) || !all_name(check) || of_the_class {
        return Err(NO_WORD.to_string());
    }
    Ok(match (below, may_miss) {
        (true, _) => REST,
        (false, true) => MAYBE,
        (false, false) => ONE,
    })
}

/// What stands between angle brackets: `<id>`, `<int:id>`, `<path:name>` or `<path..>`.
fn angle(inner: &str) -> Read {
    if let Some(name) = inner.strip_suffix("..") {
        return if all_name(name) {
            Ok(REST)
        } else {
            Err(NO_WORD.to_string())
        };
    }
    match inner.split_once(':') {
        None if !inner.is_empty() && all_name(inner) => Ok(ONE),
        Some((kind, name)) if !name.is_empty() && all_name(name) => {
            kind_of(kind).ok_or_else(|| NO_WORD.to_string())
        }
        _ => Err(NO_WORD.to_string()),
    }
}

/// `$id`, or a `$` alone at the end, which takes everything below.
fn dollar(chars: &[char], at: usize, start: bool) -> Result<(&'static str, usize), String> {
    let mut end = at + 1;
    while chars.get(end).is_some_and(|c| is_name(*c)) {
        end += 1;
    }
    let closes = chars.get(end).is_none_or(|c| matches!(c, '?' | '#'));
    match end - at {
        1 if start && closes => Ok((REST, end)),
        1 => Err(NO_WORD.to_string()),
        _ => Ok((ONE, end)),
    }
}

/// `:name` with what may follow it: a pattern in brackets and `?`, `*` or `+`.
fn named(chars: &[char], start: usize) -> Result<(&'static str, usize), String> {
    let mut end = start;
    while chars.get(end).is_some_and(|c| is_name(*c)) {
        end += 1;
    }
    let mut read = ONE;
    if chars.get(end) == Some(&'(') {
        let close = closing(chars, end, '(', ')')?;
        let limit: String = chars[end + 1..close - 1].iter().collect();
        read = limited(&limit)?;
        end = close;
    }
    Ok(match chars.get(end) {
        // A `?` that starts a query is followed by a name; one that says "may be left out" ends
        // the segment.
        Some('?') if matches!(chars.get(end + 1), None | Some('/')) => {
            (if read == ONE { MAYBE } else { read }, end + 1)
        }
        Some('*' | '+') => (REST, end + 1),
        _ => (read, end),
    })
}

/// The names of the parts of an address as it was written (`id` in `/orders/:id`).
pub fn parameters(written: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (at, _) in written.match_indices([':', '{', '[', '<', '$', '*']) {
        let behind = written[at + 1..].trim_start_matches(['.', '*', '/', ':', '{', '[']);
        let end = behind.find(|c| !is_name(c)).unwrap_or(behind.len());
        let name = &behind[..end];
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn all_name(text: &str) -> bool {
    text.chars().all(|c| is_name(c) || c == '-')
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
            ("/files/:rest(.+)", "/files/{*}"),
            ("/files/{tail:.*}", "/files/{*}"),
            ("/files/{path:.+}", "/files/{*}"),
            ("/files/{**slug}", "/files/{*}"),
            ("/files/<path..>", "/files/{*}"),
            ("/files/$", "/files/{*}"),
            ("/tickets/{id?}", "/tickets/{?}"),
            ("/tickets/{id:int?}", "/tickets/{?}"),
            ("/tickets/{page:int=1}", "/tickets/{?}"),
            ("/tickets/{id=5}", "/tickets/{?}"),
            ("/tickets/:id(\\d+)?", "/tickets/{?}"),
            ("/[[lang]]/tickets", "/{?}/tickets"),
            ("/[[lang=locale]]/tickets", "/{?}/tickets"),
            ("/tickets[/{id}]", "/tickets/{?}"),
            ("/tickets{/:id}", "/tickets/{?}"),
            ("/files{/*rest}", "/files/{*}"),
            ("/tickets/$id/notes", "/tickets/{}/notes"),
            ("/tickets/#{ticket.id}/notes", "/tickets/{}/notes"),
            ("/tickets/{id:int}", "/tickets/{}"),
            ("/tickets/{id:int:min(1)}", "/tickets/{}"),
            ("/tickets/{id:[0-9]+}", "/tickets/{}"),
            ("/tickets/{id:\\d{4}}", "/tickets/{}"),
            ("/tickets/{id:[^/]+}", "/tickets/{}"),
            ("/tickets/{order.id}", "/tickets/{}"),
            ("/tickets/[id=integer]", "/tickets/{}"),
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
            ("/users{/:id/edit}", "pattern"),
            ("/users{/edit}", "pattern"),
            ("/users[/{id}[/{tab}]]", "pattern"),
            ("/users/{id:.*x}", "pattern"),
            ("/users/{id:\\S+}", "pattern"),
            ("/users/{id:(a|b/c)}", "pattern"),
            ("/users/{{id}}", "pattern"),
            ("/users/<regex('a.b'):id>", "pattern"),
            ("/users/<%= id %>", "pattern"),
            ("/api/[controller]", "pattern"),
            ("/users/:id(.*x)", "pattern"),
            ("/orders/7:cancel", "pattern"),
            ("/orders/$/x$", "pattern"),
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
    fn the_parts_of_an_address_keep_their_names_for_who_asks() {
        for (written, want) in [
            ("/:teamId/members/:id?", vec!["teamId", "id"]),
            ("/{team_id}/x/{path:.*}", vec!["team_id", "path"]),
            ("/[team]/[[...rest]]", vec!["team", "rest"]),
            ("/<int:order_id>", vec!["int", "order_id"]),
            ("/orders", vec![]),
        ] {
            assert_eq!(parameters(written), want, "{written}");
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
