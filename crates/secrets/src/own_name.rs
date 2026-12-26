//! Whose value a quoted text is, for the findings of the named-literal shape (S13).
//!
//! The shape's pattern asks for a credential name and a long quoted text within 40 characters of
//! it. That is right for masking, which may hide too much. A finding also says that the text IS
//! the credential, and in
//!
//! ```text
//! {'x-api-key': FORECAST_KEY, 'x-api-host': '<a host of 24 or more characters>'}
//! ```
//!
//! it is the value of the next name. [`belongs_to_another_name`] is true only when the line itself
//! proves that: the text is the whole value of a name of its own, that name is a plainly harmless
//! one (a host, an address, a region), and every credential name the pattern read is closed off in
//! front of it with a value that holds no secret. What that value may be depends on the file: a
//! bare word is a variable in a programming language and the secret itself in YAML or a shell
//! script ([`language`]).
//!
//! Everything that can't be read this way (a fallback, an argument, a type between name and value,
//! code inside a text, a `name`/`value` pair, a short text as the credential's own value, a name
//! nobody listed as harmless) stays a finding, and so does a text that looks like a key whatever
//! its name says ([`looks_like_a_key`]).

use self::language::Language;
use crate::shapes::re_secret_name;
use crate::twins::identifier_words;

pub(crate) mod language;

/// The most of a line that is read in front of a text. In a longer one the finding stays.
const LINE_CAP: usize = 4096;

/// Last words of a name whose value is a machine or a place, whatever stands in front
/// (`authDomain`).
const HOST_WORDS: &[&str] = &[
    "host",
    "hosts",
    "hostname",
    "domain",
    "domains",
    "subdomain",
    "origin",
    "origins",
    "referer",
    "server",
    "region",
    "zone",
];

/// Last words of other names whose value is no credential, unless a word of [`RISKY_PARTS`]
/// stands in the name too. A name that is in neither list stays a finding: a service (`sendgrid`)
/// and an `id` as well, since their value can be the credential.
const HARMLESS_WORDS: &[&str] = &[
    "url",
    "urls",
    "uri",
    "baseurl",
    "apiurl",
    "href",
    "endpoint",
    "path",
    "pathname",
    "route",
    "address",
    "addr",
    "email",
    "sender",
    "recipient",
    "file",
    "filename",
    "folder",
    "directory",
    "dir",
    "name",
    "title",
    "label",
    "description",
    "category",
    "type",
    "kind",
    "format",
    "encoding",
    "charset",
    "accept",
    "agent",
    "algorithm",
    "alg",
    "locale",
    "language",
    "timezone",
    "model",
    "version",
    "table",
    "schema",
    "database",
    "collection",
    "bucket",
    "queue",
    "topic",
    "namespace",
    "package",
    "module",
    "image",
    "icon",
    "class",
    "color",
];

/// Parts of a name that is secret itself, or whose address opens something: `webhookUrl`,
/// `signaturePath`. They count anywhere in a word (`dbpass`, `oauth`).
const RISKY_PARTS: &[&str] = &[
    "pass", "auth", "cred", "crypt", "refresh", "access", "bearer", "sign", "sig", "hmac", "hash",
    "digest", "salt", "seed", "mnemonic", "phrase", "jwt", "sess", "cookie", "cert", "priv", "otp",
    "nonce", "licen", "hook", "invite", "reset", "magic", "login", "dsn", "conn", "vault", "raw",
    "value",
];

/// Last words of a credential name that make its value a description (`tokenName: 'x'`), so the
/// credential itself may be the next text.
const DESCRIPTION_WORDS: &[&str] = &[
    "name", "label", "ref", "field", "header", "env", "var", "kind", "type",
];

/// Last words of a name whose number is a count or a limit (`max_tokens: 1024`). Under every other
/// credential name a number can be the credential.
const COUNT_WORDS: &[&str] = &[
    "tokens", "count", "usage", "budget", "limit", "min", "max", "length", "len", "size", "bits",
    "rounds", "age", "ttl", "expiry", "expires", "timeout", "seconds", "minutes", "hours", "days",
];

/// Values that say there is none.
const NO_VALUE_WORDS: &[&str] = &["null", "~", "none", "nil", "undefined"];

/// Words that may stand in front of a token (`Bearer ${token}`) and are no secret.
const SCHEME_WORDS: &[&str] = &["bearer", "basic", "token", "apikey"];

/// One piece of a line between separators or brackets: `name: value`, an argument, a statement.
struct Entry {
    start: usize,
    /// Where it was closed by a separator or a bracket; `None` while it is still open.
    end: Option<usize>,
    /// The first `:`, `=`, `:=` or `=>` at its own level: where it starts and where it ends.
    assign: Option<(usize, usize)>,
    parent: Option<usize>,
    /// The bracket it stands in, when that was opened on this line.
    bracket: Option<u8>,
}

impl Entry {
    fn new(start: usize, parent: Option<usize>, bracket: Option<u8>) -> Self {
        Self {
            start,
            end: None,
            assign: None,
            parent,
            bracket,
        }
    }
}

/// The content of a quoted text in front of the one asked about.
struct Quoted {
    start: usize,
    end: usize,
}

/// A line up to the opening quote of the text asked about.
struct Line<'a> {
    text: &'a str,
    entries: Vec<Entry>,
    quoted: Vec<Quoted>,
    /// The entry the text stands in.
    current: usize,
    /// A bare word on the right side is a variable, not a text.
    bare_is_variable: bool,
}

/// Whether the quoted text with the content `value` is shown by its own line to be the value of
/// another name than the credential names between `name_start` (where the pattern matched) and the
/// text.
pub(crate) fn belongs_to_another_name(
    text: &str,
    name_start: usize,
    value: std::ops::Range<usize>,
    language: &mut Language<'_>,
) -> bool {
    let value_start = value.start;
    let line_start = text[..value_start].rfind('\n').map_or(0, |i| i + 1);
    let Some(quote) = value_start.checked_sub(1).filter(|q| *q >= name_start) else {
        return false;
    };
    if name_start < line_start
        || value_start - line_start > LINE_CAP
        || !matches!(text.as_bytes()[quote], b'"' | b'\'')
    {
        return false;
    }
    let Some(line) = Line::read(
        &text[line_start..quote],
        language.bare_word_is_variable(line_start),
    ) else {
        return false;
    };
    line.text_has_its_own_name(&text[value])
        && re_secret_name()
            .find_iter(&text[name_start..quote])
            .all(|m| line.is_settled(name_start - line_start + m.start()))
}

impl<'a> Line<'a> {
    /// `None` when the text is not in plain code: the line opens a text that is still open, or
    /// escapes a quote (code inside a text), or its brackets don't pair.
    fn read(text: &'a str, in_language: bool) -> Option<Self> {
        let bytes = text.as_bytes();
        // What stands in a comment is not code: a bare word there is a text again.
        let mut bare_is_variable = in_language && !text.trim_start().starts_with(['*', '#']);
        let mut entries = vec![Entry::new(0, None, None)];
        let mut quoted = Vec::new();
        // The open entry of every bracket that is open, outermost first.
        let mut open = vec![0usize];
        let mut i = 0;
        while i < bytes.len() {
            let at = *open.last()?;
            let mut step = 1;
            match bytes[i] {
                quote @ (b'"' | b'\'' | b'`') => {
                    let end = closing_quote(bytes, i + 1, quote)?;
                    quoted.push(Quoted { start: i + 1, end });
                    step = end + 1 - i;
                }
                b'\\' => return None,
                b'/' if matches!(bytes.get(i + 1), Some(b'/' | b'*')) => bare_is_variable = false,
                b'#' if bytes.get(i + 1) == Some(&b' ') => bare_is_variable = false,
                b'-' if bytes[i..].starts_with(b"-- ") => bare_is_variable = false,
                b'<' if bytes[i..].starts_with(b"<!--") => bare_is_variable = false,
                bracket @ (b'(' | b'[' | b'{') => {
                    entries.push(Entry::new(i + 1, Some(at), Some(bracket)));
                    open.push(entries.len() - 1);
                }
                bracket @ (b')' | b']' | b'}') => {
                    entries[at].end = Some(i);
                    match entries[at].bracket {
                        Some(opened) if closes(opened, bracket) => {
                            open.pop();
                        }
                        Some(_) => return None,
                        // It closes a bracket of an earlier line.
                        None => {
                            entries.push(Entry::new(i + 1, None, None));
                            open = vec![entries.len() - 1];
                        }
                    }
                }
                b',' | b';' => {
                    entries[at].end = Some(i);
                    let next = Entry::new(i + 1, entries[at].parent, entries[at].bracket);
                    entries.push(next);
                    open.pop();
                    open.push(entries.len() - 1);
                }
                b':' | b'=' => {
                    let (len, assigns) = operator(bytes, i);
                    if assigns && entries[at].assign.is_none() {
                        entries[at].assign = Some((i, i + len));
                    }
                    step = len;
                }
                _ => {}
            }
            i += step;
        }
        let current = *open.last()?;
        Some(Self {
            text,
            entries,
            quoted,
            current,
            bare_is_variable,
        })
    }

    /// The name of an entry that is a plain `name: value`.
    fn name_of(&self, entry: &Entry) -> Option<&'a str> {
        let (at, _) = entry.assign?;
        let name = self.text[entry.start..at].trim();
        is_plain_name(name).then_some(name)
    }

    /// The text is the whole value of a name that is plainly harmless, and does not
    /// stand inside the value of a credential name.
    fn text_has_its_own_name(&self, value: &str) -> bool {
        let entry = &self.entries[self.current];
        let (Some(name), Some((_, after))) = (self.name_of(entry), entry.assign) else {
            return false;
        };
        if !self.text[after..].trim().is_empty() || !is_harmless(name, value) {
            return false;
        }
        let mut above = entry.parent;
        while let Some(i) = above {
            let outer = &self.entries[i];
            if let Some((at, _)) = outer.assign {
                if re_secret_name().is_match(&self.text[outer.start..at]) {
                    return false;
                }
            }
            above = outer.parent;
        }
        true
    }

    /// The credential name at `at` has a value of its own that ended before the text.
    fn is_settled(&self, at: usize) -> bool {
        let mut inside = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.start <= at && e.end.is_none_or(|end| at < end))
            .max_by_key(|(_, e)| e.start)
            .map(|(i, _)| i);
        while let Some(i) = inside {
            let entry = &self.entries[i];
            if let Some((_, after)) = entry.assign {
                return match (self.name_of(entry), entry.end) {
                    (Some(name), Some(end)) => {
                        is_credential_name(name) && self.is_no_secret(name, after, end)
                    }
                    _ => false,
                };
            }
            // `{apiKey, host: '...'}`: the short form of `apiKey: apiKey`.
            if let (true, Some(b'{'), Some(end)) = (self.bare_is_variable, entry.bracket, entry.end)
            {
                if is_identifier(self.text[entry.start..end].trim()) {
                    return true;
                }
            }
            inside = entry.parent;
        }
        false
    }

    /// The value of `name` between `start` and `end` holds nothing that could be a secret itself.
    fn is_no_secret(&self, name: &str, start: usize, end: usize) -> bool {
        let value = self.text[start..end].trim();
        if !self.bare_is_variable {
            return is_no_text(value);
        }
        let mut words = value.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        let is_a_number = !names_a_count(name) && words.any(is_number);
        // A long bare run with digits is no variable.
        let mut runs = value.split(|c: char| !(c.is_ascii_alphanumeric() || "+/=_-".contains(c)));
        let is_long_run =
            |run: &str| run.len() >= 16 && run.bytes().filter(u8::is_ascii_digit).count() >= 3;
        if value.is_empty() || is_a_number || runs.any(is_long_run) {
            return false;
        }
        let mut quoted = self.quoted.iter();
        quoted.all(|q| {
            let content = &self.text[q.start..q.end];
            let inside = start <= q.start && q.end <= end;
            !inside
                || is_filled_in(content)
                || (self.is_only_argument(q) && is_variable_name(content))
        })
    }

    /// `env('API_KEY')`, `environ['API_KEY']`: the text is all that is handed to a call or a lookup.
    /// A second argument is a default, and an item of a list is a value.
    fn is_only_argument(&self, quoted: &Quoted) -> bool {
        let before = self.text[..quoted.start - 1].trim_end();
        let called = before.strip_suffix(['(', '[']).is_some_and(|called| {
            called.ends_with(|c: char| c.is_ascii_alphanumeric() || "_$)].!".contains(c))
        });
        let after = self.text[quoted.end + 1..].trim_start();
        called && after.starts_with([')', ']'])
    }
}

/// A value in a file without variables that is none: empty, `null`, or a placeholder alone, with
/// or without quotes.
fn is_no_text(value: &str) -> bool {
    let bare = ['"', '\'']
        .iter()
        .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(value)
        .trim();
    // In capitals: `$ecret1` is a password in YAML.
    let shell_variable = bare.strip_prefix('$').is_some_and(is_variable_name);
    NO_VALUE_WORDS.iter().any(|w| bare.eq_ignore_ascii_case(w))
        || shell_variable
        // `{word}` alone is a map in YAML; a placeholder has its `$` or a second brace.
        || ((bare.is_empty() || bare.contains("${") || bare.contains("{{")) && is_filled_in(bare))
}

fn closes(opened: u8, closed: u8) -> bool {
    matches!((opened, closed), (b'(', b')') | (b'[', b']') | (b'{', b'}'))
}

/// Where the text opened by `quote` ends, `from` being its first byte.
fn closing_quote(bytes: &[u8], from: usize, quote: u8) -> Option<usize> {
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == quote => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// The length of the operator at `at` (a `:` or `=`) and whether it gives a name its value: `:`,
/// `=`, `:=` and `=>` do, `::` and the comparisons don't.
fn operator(bytes: &[u8], at: usize) -> (usize, bool) {
    let next = bytes.get(at + 1).copied();
    if bytes[at] == b':' {
        return match next {
            Some(b':') => (2, false),
            Some(b'=') => (2, true),
            _ => (1, true),
        };
    }
    let compared = at > 0 && matches!(bytes[at - 1], b'!' | b'<' | b'>');
    match next {
        Some(b'=') if bytes.get(at + 2) == Some(&b'=') => (3, false),
        Some(b'=') => (2, false),
        Some(b'>') => (2, true),
        _ => (1, !compared),
    }
}

/// `host`, `'x-api-host'`, `const host`, `headers['x-api-host']`, `host?`: names and what declares
/// them, no expression.
fn is_plain_name(name: &str) -> bool {
    let name = name.strip_suffix('?').unwrap_or(name);
    name.bytes().any(|b| b.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || "_$.-[]'\"".contains(c))
}

/// The last name in `name`, as words: `const apiHost` is `api`, `host`.
fn last_words(name: &str) -> Vec<String> {
    let last = name
        .trim_end_matches(['?', ']', '\'', '"'])
        .rsplit(|c: char| c.is_whitespace() || "[]'\".".contains(c))
        .next()
        .unwrap_or(name);
    identifier_words(last)
}

/// A name whose value is plainly no credential, with a value that does not look like one.
/// Everything else, an unknown name too, is in doubt.
fn is_harmless(name: &str, value: &str) -> bool {
    let words = last_words(name);
    let Some(last) = words.last() else {
        return false;
    };
    let last = last.trim_end_matches(|c: char| c.is_ascii_digit());
    if re_secret_name().is_match(name) {
        return false;
    }
    if HOST_WORDS.contains(&last) || last.ends_with("host") {
        // The first label of a cloud host is often random.
        return is_host_name(value) || !looks_like_a_key(value);
    }
    HARMLESS_WORDS.contains(&last)
        && !words
            .iter()
            .any(|w| RISKY_PARTS.iter().any(|part| w.contains(part)))
        && !looks_like_a_key(value)
}

/// Lowercase labels with a dot between them, the last one of letters.
fn is_host_name(value: &str) -> bool {
    value.rsplit_once('.').is_some_and(|(labels, last)| {
        last.len() >= 2
            && last.bytes().all(|b| b.is_ascii_lowercase())
            && labels
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b))
    })
}

/// Digits stand between the letters of a long run, as in a random text (`WeatherReport2024` is a
/// word with a number behind it), or all of it is hexadecimal with dashes, as in a UUID.
pub(crate) fn looks_like_a_key(value: &str) -> bool {
    let has_letter = value.bytes().any(|b| b.is_ascii_alphabetic());
    let is_mixed = |run: &str| {
        let digits = run.bytes().filter(u8::is_ascii_digit).count();
        let between = run.trim_matches(|c: char| c.is_ascii_digit());
        let has = |test: fn(&u8) -> bool| run.as_bytes().iter().any(test);
        let cases = has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase);
        between.bytes().any(|b| b.is_ascii_digit())
            && ((run.len() >= 16 && digits >= 3) || (run.len() >= 8 && cases))
    };
    let is_hex = value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    (is_hex && has_letter && value.bytes().any(|b| b.is_ascii_digit()))
        || value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(is_mixed)
}

fn is_number(value: &str) -> bool {
    value.len() >= 4 && value.bytes().all(|b| b.is_ascii_digit() || b == b'_')
}

/// `max_tokens`, `keyLength`: a number under it says how many.
fn names_a_count(name: &str) -> bool {
    last_words(name)
        .last()
        .is_some_and(|last| COUNT_WORDS.contains(&last.as_str()))
}

/// A name that says its value is a credential. Not a bare `key`, which as often names the thing
/// the next text is the value of, and not a `tokenName`.
fn is_credential_name(name: &str) -> bool {
    let words = last_words(name);
    let Some(last) = words.last() else {
        return false;
    };
    let bare_key = words.len() == 1 && matches!(last.as_str(), "key" | "keys");
    !bare_key
        && !DESCRIPTION_WORDS.contains(&last.as_str())
        && (last == "authorization" || re_secret_name().is_match(name))
}

fn is_identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// `FORECAST_KEY`: capitals with at most two digits, as an environment variable is written.
fn is_variable_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_uppercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && text.bytes().filter(u8::is_ascii_digit).count() <= 2
}

/// Nothing is written out in `content`: it is empty, or what it holds is filled in at run time
/// (`${token}`, `#{token}`, `{token}`, `{{ token }}`), with at most a scheme in front.
fn is_filled_in(content: &str) -> bool {
    let mut fixed = String::with_capacity(content.len());
    let mut inside = String::new();
    let mut depth = 0usize;
    let mut placeholders = 0;
    for c in content.chars() {
        match c {
            '{' => {
                if depth == 0 && fixed.ends_with(['$', '#']) {
                    fixed.pop();
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    // A default in it (`${API_KEY:-text}`) is a text that is written out.
                    if !is_reference(inside.trim()) {
                        return false;
                    }
                    placeholders += 1;
                    inside.clear();
                }
            }
            _ if depth == 0 => fixed.push(c),
            _ => inside.push(c),
        }
    }
    let fixed = fixed.trim();
    depth == 0
        && (fixed.is_empty()
            || (placeholders > 0 && SCHEME_WORDS.iter().any(|w| fixed.eq_ignore_ascii_case(w))))
}

/// `token`, `secrets.API_KEY`, `.Values.apiKey`, `getToken()`.
fn is_reference(text: &str) -> bool {
    text.bytes().any(|b| b.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_$.()[]?!".contains(c))
}
