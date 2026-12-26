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
//! it is the value of the next name. A finding is left out only on proof, and the proof has two
//! parts, both on the text's own line ([`belongs_to_another_name`]):
//!
//! 1. The text is the whole value of a field of its own, and looks like what that field holds: a
//!    host name under a host's name, a model name under `model` ([`is_what_its_name_says`]).
//! 2. Every credential name on the line has a value in which nothing is written out: none at all,
//!    a placeholder, a known lookup of a setting, a count, or a variable
//!    ([`Line::holds_nothing`]). A bare word is a variable only where the file is certainly code
//!    ([`language`]).
//!
//! There is no list of what stays a finding: everything this module can't show stays one.

use std::ops::Range;

use self::language::Language;
use crate::shapes::re_secret_name;
use crate::twins::identifier_words;

pub(crate) mod language;

/// The longest line that is read. In a longer one the finding stays.
const LINE_CAP: usize = 4096;

/// Last words of a name whose value is a machine (`x-api-host`, `authDomain`).
const HOST_WORDS: &[&str] = &["host", "hostname", "domain", "server"];

/// Last labels of a host name that have more than three letters.
const LONG_LAST_LABELS: &[&str] = &["info", "cloud", "local", "internal", "online", "tech"];

/// Calls and tables that look a setting up by its name, up to the name, with what closes them.
const LOOKUPS: &[(&str, &str)] = &[
    ("env(", ")"),
    ("getenv(", ")"),
    ("os.getenv(", ")"),
    ("os.Getenv(", ")"),
    ("System.getenv(", ")"),
    ("Deno.env.get(", ")"),
    ("os.environ.get(", ")"),
    ("environ.get(", ")"),
    ("ENV.fetch(", ")"),
    ("process.env[", "]"),
    ("import.meta.env[", "]"),
    ("Bun.env[", "]"),
    ("os.environ[", "]"),
    ("environ[", "]"),
    ("ENV[", "]"),
    ("$_ENV[", "]"),
];

/// The same with the name behind a dot (`process.env.API_KEY`).
const LOOKUP_PATHS: &[&str] = &["process.env.", "import.meta.env.", "Bun.env."];

/// What may stand behind a lookup or a variable and writes nothing out.
const EMPTY_ENDINGS: &[&str] = &["!", " as string", "|| ''", "|| \"\"", "?? ''", "?? \"\""];

/// Last words of a name whose number says how many (`tokenCount: 128000`).
const COUNT_WORDS: &[&str] = &[
    "count", "limit", "length", "size", "ttl", "timeout", "budget",
];

/// Words that make `tokens` behind them a number of tokens (`max_tokens: 1024`).
const QUANTITY_WORDS: &[&str] = &["max", "min", "total", "input", "output"];

/// What may stand in front of a name that gets its value.
const DECLARING_WORDS: &[&str] = &[
    "const",
    "let",
    "var",
    "export",
    "static",
    "readonly",
    "public",
    "private",
    "protected",
    "-",
];

/// Words that may stand in front of a placeholder (`Bearer ${token}`) and are no secret.
const SCHEME_WORDS: &[&str] = &["bearer", "basic", "token"];

/// One piece of a line between separators or brackets: `name: value`, an argument, a statement.
struct Entry {
    start: usize,
    /// Where it was closed by a separator or a bracket; the end of the line when it was not.
    end: usize,
    /// The first `:`, `=`, `:=` or `=>` at its own level: where it starts and where it ends.
    assign: Option<(usize, usize)>,
    parent: Option<usize>,
    /// The bracket it stands in, when that was opened on this line.
    bracket: Option<u8>,
}

/// A line in entries, with the places of its quoted texts (without their quotes).
struct Line<'a> {
    text: &'a str,
    entries: Vec<Entry>,
    quoted: Vec<Range<usize>>,
}

/// Whether the line of the quoted text with the content `value` proves that the text is the value
/// of another field than the credential names on it.
pub(crate) fn belongs_to_another_name(
    text: &str,
    value: Range<usize>,
    language: &mut Language<'_>,
) -> bool {
    let line_start = text[..value.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[value.end..]
        .find('\n')
        .map_or(text.len(), |i| value.end + i);
    if line_end - line_start > LINE_CAP {
        return false;
    }
    let Some(line) = Line::read(&text[line_start..line_end]) else {
        return false;
    };
    let own = value.start - line_start..value.end - line_start;
    line.has_its_own_field(&own)
        && re_secret_name()
            .find_iter(line.text)
            .filter(|name| !own.contains(&name.start()))
            .all(|name| line.holds_nothing(name.start(), line_start, language))
}

impl<'a> Line<'a> {
    /// `None` when a text on the line is still open, a quote is escaped (code inside a text) or
    /// the brackets don't pair.
    fn read(text: &'a str) -> Option<Self> {
        let bytes = text.as_bytes();
        let entry = |start, parent, bracket| Entry {
            start,
            end: bytes.len(),
            assign: None,
            parent,
            bracket,
        };
        let mut entries = vec![entry(0, None, None)];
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
                    quoted.push(i + 1..end);
                    step = end + 1 - i;
                }
                b'\\' => return None,
                bracket @ (b'(' | b'[' | b'{') => {
                    entries.push(entry(i + 1, Some(at), Some(bracket)));
                    open.push(entries.len() - 1);
                }
                bracket @ (b')' | b']' | b'}') => {
                    entries[at].end = i;
                    match entries[at].bracket {
                        Some(opened) if closes(opened, bracket) => {
                            open.pop();
                        }
                        Some(_) => return None,
                        // It closes a bracket of an earlier line.
                        None => {
                            entries.push(entry(i + 1, None, None));
                            open = vec![entries.len() - 1];
                        }
                    }
                }
                b',' | b';' => {
                    entries[at].end = i;
                    let next = entry(i + 1, entries[at].parent, entries[at].bracket);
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
        Some(Self {
            text,
            entries,
            quoted,
        })
    }

    /// The innermost entry around `at`.
    fn entry_at(&self, at: usize) -> Option<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.start <= at && at < e.end)
            .max_by_key(|e| e.start)
    }

    /// The name and the place of the value of an entry that is a plain `name: value`.
    fn field(&self, entry: &Entry) -> Option<(&'a str, Range<usize>)> {
        let (at, after) = entry.assign?;
        let name = self.text[entry.start..at].trim();
        let value = &self.text[after..entry.end];
        let start = after + value.len() - value.trim_start().len();
        is_plain_name(name).then_some((name, start..start + value.trim().len()))
    }

    /// The quoted text `own` is the whole value of a field and is what the field's name says.
    fn has_its_own_field(&self, own: &Range<usize>) -> bool {
        let field = self.entry_at(own.start).and_then(|e| self.field(e));
        field.is_some_and(|(name, value)| {
            self.quoted.contains(own)
                && value == (own.start - 1..own.end + 1)
                && is_what_its_name_says(name, &self.text[own.clone()])
        })
    }

    /// Nothing is written out for the credential name at `at`: as the value of the field it
    /// stands in, or, when there is none, as the bare name alone (`{apiKey, ...}`).
    fn holds_nothing(&self, at: usize, line_start: usize, language: &mut Language<'_>) -> bool {
        let Some(mut entry) = self.entry_at(at) else {
            return false;
        };
        let alone = self.text[entry.start..entry.end].trim();
        if entry.assign.is_none() && is_variable(alone) && language.is_code(line_start + at) {
            return true;
        }
        while entry.assign.is_none() {
            let Some(parent) = entry.parent else {
                return false;
            };
            entry = &self.entries[parent];
        }
        let Some((name, place)) = self.field(entry) else {
            return false;
        };
        let value = &self.text[place.clone()];
        let without_ending = without_empty_ending(value);
        value.is_empty()
            || matches!(value, "null" | "''" | "\"\"")
            || is_placeholder(value)
            || is_lookup(without_ending)
            || (names_a_count(name) && is_number(value))
            || ((is_variable(without_ending) || is_filled_f_string(value))
                && language.is_code(line_start + place.start))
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

/// `host`, `'x-api-host'`, `const host`, `headers['x-api-host']`, `host?`: one name and what
/// declares it.
fn is_plain_name(name: &str) -> bool {
    let mut words = name.split_whitespace().rev();
    let name = words.next().unwrap_or_default();
    name.bytes().any(|b| b.is_ascii_alphabetic())
        && name
            .strip_suffix('?')
            .unwrap_or(name)
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_$.-[]'\"".contains(c))
        && words.all(|word| DECLARING_WORDS.contains(&word))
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

/// The value has the form of what the name says it is.
fn is_what_its_name_says(name: &str, value: &str) -> bool {
    if re_secret_name().is_match(name) || looks_like_a_key(value) {
        return false;
    }
    (names_a_host(name) && is_host_name(value))
        || (last_words(name).last().is_some_and(|last| last == "model") && is_model_name(value))
}

/// `x-api-host`, `authDomain`, `dbhost`.
pub(crate) fn names_a_host(name: &str) -> bool {
    last_words(name)
        .last()
        .is_some_and(|last| HOST_WORDS.contains(&last.as_str()) || last.ends_with("host"))
}

/// Lowercase labels with dots between them, the last one as a host name ends.
pub(crate) fn is_host_name(value: &str) -> bool {
    value.rsplit_once('.').is_some_and(|(labels, last)| {
        last.bytes().all(|b| b.is_ascii_lowercase())
            && (matches!(last.len(), 2 | 3) || LONG_LAST_LABELS.contains(&last))
            && labels.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
    })
}

/// Lowercase words and short numbers with dashes between them, as in `<name>-3-5-large-20241022`.
fn is_model_name(value: &str) -> bool {
    let parts: Vec<&str> = value.split(['-', '.']).collect();
    let is_word = |part: &str| part.bytes().all(|b| b.is_ascii_lowercase());
    let is_number = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let is_lowercase = !value.bytes().any(|b| b.is_ascii_uppercase());
    is_lowercase
        && parts.len() >= 3
        && parts.iter().all(|part| {
            let is_short = part.bytes().all(|b| b.is_ascii_alphanumeric()) && part.len() <= 4;
            !part.is_empty() && part.len() <= 12 && (is_word(part) || is_number(part) || is_short)
        })
        && is_word(parts[0])
        && parts.iter().any(|part| is_number(part))
}

/// Digits stand between the letters of a run, as in a random text (`WeatherReport2024` is a word
/// with a number behind it), or all of it is hexadecimal with dashes, as in a UUID.
fn looks_like_a_key(value: &str) -> bool {
    let has = |test: fn(&u8) -> bool| value.as_bytes().iter().any(test);
    let is_hex = value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    (is_hex && has(u8::is_ascii_alphabetic) && has(u8::is_ascii_digit))
        || has_long_random_run(value)
        || runs(value).any(|run| {
            let has = |test: fn(&u8) -> bool| run.as_bytes().iter().any(test);
            run.len() >= 8
                && has(u8::is_ascii_uppercase)
                && has(u8::is_ascii_lowercase)
                && has_digit_between_letters(run)
        })
}

/// A run of 16 or more letters and digits with at least three digits, some between the letters.
/// Shorter ones are in names as well (`OAuth2Client`, `Base64Codec`).
pub(crate) fn has_long_random_run(value: &str) -> bool {
    runs(value).any(|run| {
        let digits = run.bytes().filter(u8::is_ascii_digit).count();
        run.len() >= 16 && digits >= 3 && has_digit_between_letters(run)
    })
}

fn runs(value: &str) -> impl Iterator<Item = &str> {
    value.split(|c: char| !c.is_ascii_alphanumeric())
}

fn has_digit_between_letters(run: &str) -> bool {
    run.trim_matches(|c: char| c.is_ascii_digit())
        .bytes()
        .any(|b| b.is_ascii_digit())
}

fn is_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit() || b == b'_')
}

/// `max_tokens`, `tokenCount`, `passwordLength`.
fn names_a_count(name: &str) -> bool {
    let words = last_words(name);
    match words.as_slice() {
        [.., before, last] if last == "tokens" => QUANTITY_WORDS.contains(&before.as_str()),
        [.., _, last] => COUNT_WORDS.contains(&last.as_str()),
        _ => false,
    }
}

/// `key!`, `key ?? ''`, `key as string` without what stands behind `key`.
fn without_empty_ending(value: &str) -> &str {
    let mut rest = value;
    while let Some(shorter) = EMPTY_ENDINGS.iter().find_map(|e| rest.strip_suffix(e)) {
        rest = shorter.trim_end();
    }
    rest
}

/// `Deno.env.get('API_KEY')`, `process.env.API_KEY`: the setting's name is all that is written.
/// Only the calls that are known: in `atob('HUNTER')` the text is the credential.
fn is_lookup(value: &str) -> bool {
    let argument = LOOKUPS
        .iter()
        .find_map(|(open, close)| value.strip_prefix(open)?.strip_suffix(close));
    let name = argument.and_then(|argument| {
        ['"', '\'']
            .iter()
            .find_map(|q| argument.trim().strip_prefix(*q)?.strip_suffix(*q))
    });
    let path = LOOKUP_PATHS.iter().find_map(|p| value.strip_prefix(p));
    name.or(path).is_some_and(is_setting_name)
}

/// `FORECAST_KEY`: capitals with at most two digits, as an environment variable is written.
fn is_setting_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_uppercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && has_few_digits(text)
}

fn has_few_digits(text: &str) -> bool {
    text.bytes().filter(u8::is_ascii_digit).count() <= 2
}

/// `apiKey`, `config.apiKey`, `await getKey()`: names and nothing else. A name with more than two
/// digits stays in doubt.
fn is_variable(text: &str) -> bool {
    let path = text.strip_prefix("await ").unwrap_or(text).trim();
    let is_name = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
    };
    has_few_digits(path)
        && path.split('.').all(|part| {
            let part = part.strip_suffix('?').unwrap_or(part);
            is_name(part.strip_suffix("()").unwrap_or(part))
        })
}

/// `${API_KEY}`, `"Bearer ${token}"`, `${{ secrets.API_KEY }}`: a reference in marks that no
/// language writes a value in, with at most a scheme in front.
fn is_placeholder(value: &str) -> bool {
    let content = ['"', '\'', '`']
        .iter()
        .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(value);
    let inside = [("${{", "}}"), ("{{", "}}"), ("${", "}"), ("#{", "}")]
        .iter()
        .find_map(|(open, close)| {
            without_scheme(content)
                .strip_prefix(open)?
                .strip_suffix(close)
        });
    inside.is_some_and(is_reference)
}

/// `f"Bearer {token}"` in Python. In another text `{token}` is written out.
fn is_filled_f_string(value: &str) -> bool {
    let content = ['"', '\'']
        .iter()
        .find_map(|q| value.strip_prefix('f')?.strip_prefix(*q)?.strip_suffix(*q));
    content
        .and_then(|c| without_scheme(c).strip_prefix('{')?.strip_suffix('}'))
        .is_some_and(is_reference)
}

fn without_scheme(content: &str) -> &str {
    content
        .split_once(' ')
        .filter(|(scheme, _)| SCHEME_WORDS.iter().any(|w| scheme.eq_ignore_ascii_case(w)))
        .map_or(content, |(_, rest)| rest)
}

/// `token`, `secrets.API_KEY`, `.Values.apiKey`, `getToken()`. A default (`API_KEY:-text`) is a
/// text that is written out.
fn is_reference(text: &str) -> bool {
    let path = text.trim();
    is_variable(path.strip_prefix('.').unwrap_or(path))
}
