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
//! proves that: the text is the whole value of a name of its own, that name says nothing about a
//! credential, and every credential name the pattern read is closed off in front of it with
//! another value. Everything that can't be read this way (a fallback, an argument, a type between
//! name and value, code inside a text, a `name`/`value` pair, a short text as the credential's own
//! value) stays a finding. The look of the text itself is never asked.

use crate::shapes::re_secret_name;
use crate::twins::{identifier_words, NAME_SUFFIX_WORDS};

/// The most of a line that is read in front of a text. In a longer one the finding stays.
const LINE_CAP: usize = 4096;

/// Words in a text's own name that leave open whether it belongs to the credential beside it:
/// `value` and its like say so, the others name something that is secret itself.
/// [`NAME_SUFFIX_WORDS`] (`default`, `prod`, `live`) count as well.
const OPEN_WORDS: &[&str] = &[
    "values",
    "val",
    "defaults",
    "fallback",
    "data",
    "content",
    "contents",
    "text",
    "string",
    "str",
    "literal",
    "raw",
    "body",
    "payload",
    "material",
    "sandbox",
    "backup",
    "current",
    "previous",
    "next",
    "other",
    "alt",
    "alternative",
    "auth",
    "authorization",
    "authentication",
    "bearer",
    "pass",
    "private",
    "access",
    "signature",
    "sig",
    "sign",
    "signed",
    "signing",
    "hmac",
    "hash",
    "digest",
    "salt",
    "seed",
    "mnemonic",
    "phrase",
    "jwt",
    "session",
    "cookie",
    "sid",
    "cert",
    "certificate",
    "pin",
    "otp",
    "code",
    "nonce",
    "license",
    "webhook",
    "dsn",
    "connection",
];

/// Last words of a credential name that make its value a description (`tokenName: 'x'`), so the
/// credential itself may be the next text.
const DESCRIPTION_WORDS: &[&str] = &[
    "name", "label", "ref", "field", "header", "env", "var", "kind", "type",
];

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

/// A quoted text in front of the one asked about: its content and the bracket it stands in.
struct Quoted {
    start: usize,
    end: usize,
    bracket: Option<u8>,
}

/// A line up to the opening quote of the text asked about.
struct Line<'a> {
    text: &'a str,
    entries: Vec<Entry>,
    quoted: Vec<Quoted>,
    /// The entry the text stands in.
    current: usize,
}

/// Whether the quoted text whose content starts at `value_start` is shown by its own line to be
/// the value of another name than the credential names between `name_start` (where the pattern
/// matched) and the text.
pub(crate) fn belongs_to_another_name(text: &str, name_start: usize, value_start: usize) -> bool {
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
    let Some(line) = Line::read(&text[line_start..quote]) else {
        return false;
    };
    line.text_has_its_own_name()
        && re_secret_name()
            .find_iter(&text[name_start..quote])
            .all(|m| line.is_settled(name_start - line_start + m.start()))
}

impl<'a> Line<'a> {
    /// `None` when the text is not in plain code: the line opens a text that is still open, or
    /// escapes a quote (code inside a text), or its brackets don't pair.
    fn read(text: &'a str) -> Option<Self> {
        let bytes = text.as_bytes();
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
                    quoted.push(Quoted {
                        start: i + 1,
                        end,
                        bracket: entries[at].bracket,
                    });
                    step = end + 1 - i;
                }
                b'\\' => return None,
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
        })
    }

    /// The name of an entry that is a plain `name: value`.
    fn name_of(&self, entry: &Entry) -> Option<&'a str> {
        let (at, _) = entry.assign?;
        let name = self.text[entry.start..at].trim();
        is_plain_name(name).then_some(name)
    }

    /// The text is the whole value of a name that has nothing to do with a credential, and does
    /// not stand inside the value of a credential name.
    fn text_has_its_own_name(&self) -> bool {
        let entry = &self.entries[self.current];
        let (Some(name), Some((_, after))) = (self.name_of(entry), entry.assign) else {
            return false;
        };
        if !self.text[after..].trim().is_empty() || !is_unrelated_name(name) {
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
                        is_credential_name(name) && self.is_no_secret(after, end)
                    }
                    _ => false,
                };
            }
            // `{apiKey, host: '...'}`: the short form of `apiKey: apiKey`.
            if let (Some(b'{'), Some(end)) = (entry.bracket, entry.end) {
                if is_identifier(self.text[entry.start..end].trim()) {
                    return true;
                }
            }
            inside = entry.parent;
        }
        false
    }

    /// The value between `start` and `end` holds nothing that could be a secret itself: no text
    /// but a variable's name in a call or an index and a token's scheme, and no long bare run with
    /// digits (an unquoted value in YAML).
    fn is_no_secret(&self, start: usize, end: usize) -> bool {
        let value = self.text[start..end].trim();
        !value.is_empty()
            && !value
                .split(|c: char| !(c.is_ascii_alphanumeric() || "+/=_-".contains(c)))
                .any(|run| run.len() >= 16 && run.bytes().filter(u8::is_ascii_digit).count() >= 3)
            && self
                .quoted
                .iter()
                .filter(|q| start <= q.start && q.end <= end)
                .all(|q| {
                    let content = &self.text[q.start..q.end];
                    let fixed = without_placeholders(content);
                    let fixed = fixed.trim();
                    fixed.is_empty()
                        || SCHEME_WORDS.iter().any(|w| fixed.eq_ignore_ascii_case(w))
                        || (matches!(q.bracket, Some(b'(' | b'[')) && is_variable_name(content))
                })
    }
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

/// A name that a credential beside it has nothing to do with. One without a word of three letters
/// (`v`, `eu`) says too little.
fn is_unrelated_name(name: &str) -> bool {
    let words = last_words(name);
    !re_secret_name().is_match(name)
        && words.iter().any(|w| w.len() >= 3)
        && !words.iter().any(|w| {
            let word = w.trim_end_matches(|c: char| c.is_ascii_digit());
            OPEN_WORDS.contains(&word) || NAME_SUFFIX_WORDS.contains(&word)
        })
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

/// `text` without what is filled in at run time: `${token}`, `#{token}`, `{token}`.
fn without_placeholders(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '{' => {
                if depth == 0 && out.ends_with(['$', '#']) {
                    out.pop();
                }
                depth += 1;
            }
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}
