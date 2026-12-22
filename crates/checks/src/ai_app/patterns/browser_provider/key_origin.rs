//! Whose key a browser client or request carries.
//!
//! `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` accuses only the app's own provider key. A key visitors
//! type in, a short-lived token the provider issued for the visitor and a client that talks to
//! the app's own server are correct, and a key the file does not trace is "not determined". So a
//! Defect needs the app's key in sight:
//!
//! - an environment variable the value reads ([`names_an_env_key`]),
//! - a key written in the file ([`KEY_PREFIXES`], or any literal where no base URL is given),
//!
//! followed through same-file bindings, object members and later assignments ([`MAX_SOURCES`]).
//! Everything else is held for a person. A client is silent only when its options are written out
//! whole, point at the app's own server or the visitor's own computer and carry no real key
//! ([`keyless_client_of_own_server`]).

use std::ops::Range;

use super::super::code::{is_ident_char, statement_end, CodeView};
use super::shapes::trimmed;
use super::{carries_auth_header, gemini, object_at, option_values, public_name, top_level_values};

/// How many pieces of the file one key is followed through.
const MAX_SOURCES: usize = 64;

/// How provider keys and other secrets start.
const KEY_PREFIXES: &[&str] = &["sk-", "sk_", "sk.", "aiza", "gsk_", "xai-", "pplx-"];

/// Parts of a variable name that say it holds a key, whatever else the name says.
const KEY_PARTS: &[&str] = &[
    "KEY",
    "APIKEY",
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "BEARER",
    "CREDENTIAL",
];

/// Parts of a variable name that say it holds an address or a setting.
const SETTING_PARTS: &[&str] = &[
    "URL", "URI", "HOST", "ENDPOINT", "DOMAIN", "BASE", "ORIGIN", "PATH", "PORT", "MODE", "MODEL",
    "VERSION", "NAME", "DEV", "PROD", "SSR", "ENV", "REGION", "PROJECT", "ORG",
];

/// Parts that make a public name's value public by design, unless [`PRIVATE_PARTS`] has one too
/// (`JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`).
const PUBLISHABLE_PARTS: &[&str] = &["ANON", "PUBLISHABLE"];

const PRIVATE_PARTS: &[&str] = &["SECRET", "SERVICE", "PRIVATE", "ADMIN", "PASSWORD"];

/// The shortest literal read as a key.
const MIN_LITERAL: usize = 4;

/// Schemes an auth header puts before the key.
const SCHEMES: &[&str] = &["bearer", "basic", "token", "key", "api-key", "apikey"];

/// Whether any of the key values is the app's own key: read from the environment or written in
/// the file. `placeholders` says a literal that does not look like a real key may be a stand-in,
/// which is so when the client names a base URL of its own.
pub(super) fn is_app_key(view: &CodeView<'_>, values: &[Range<usize>], placeholders: bool) -> bool {
    let mut seen: Vec<Range<usize>> = Vec::new();
    let mut open: Vec<Range<usize>> = values.to_vec();
    while let Some(value) = open.pop() {
        if seen.contains(&value) || seen.len() >= MAX_SOURCES {
            continue;
        }
        if names_an_env_key(view, value.clone())
            || writes_a_key(view, value.clone())
            || (!placeholders && writes_a_literal(view, value.clone()))
        {
            return true;
        }
        open.extend(sources(view, value.clone()));
        seen.push(value);
    }
    false
}

/// Whether a literal anywhere in `value` has the shape of a real key.
fn writes_a_key(view: &CodeView<'_>, value: Range<usize>) -> bool {
    view.strings_in(value)
        .any(|s| looks_like_a_key(without_scheme(&s.text)))
}

/// Whether the code at `value` reads an environment variable that holds a key: a name with a
/// public prefix, or a name read from `process.env` or `import.meta.env`. An address, a setting
/// or a key that is public by design (`VITE_SUPABASE_ANON_KEY`) is not one.
fn names_an_env_key(view: &CodeView<'_>, value: Range<usize>) -> bool {
    let names = view.identifiers_in(value.clone());
    let reads_env = names.contains(&"env");
    names
        .into_iter()
        .chain(view.strings_in(value).map(|s| s.text.as_str()))
        .any(|name| {
            (public_name(name) || (reads_env && is_constant_name(name))) && may_name_a_key(name)
        })
}

fn is_constant_name(name: &str) -> bool {
    name.len() > 1
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn may_name_a_key(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let has = |parts: &[&str]| name.split('_').any(|part| parts.contains(&part));
    if has(PUBLISHABLE_PARTS) && !has(PRIVATE_PARTS) {
        return false;
    }
    has(KEY_PARTS) || !has(SETTING_PARTS)
}

/// Whether a literal has the shape of a real key: a known prefix, or a long run of letters and
/// digits.
fn looks_like_a_key(text: &str) -> bool {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    KEY_PREFIXES.iter().any(|p| lower.starts_with(p))
        || (text.len() >= 32
            && text.chars().any(|c| c.is_ascii_digit())
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '=')))
}

/// A header value without its scheme: `Bearer abc` is `abc`, `Bearer ` is empty.
fn without_scheme(text: &str) -> &str {
    let text = text.trim();
    let (first, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    if SCHEMES.iter().any(|s| first.eq_ignore_ascii_case(s)) {
        rest.trim()
    } else {
        text
    }
}

/// Whether the value itself is (or may be) a literal with text: one at the value's own bracket
/// depth, not an argument of a call, a lookup or a side of a comparison. A separator of a few
/// characters is not one.
fn writes_a_literal(view: &CodeView<'_>, value: Range<usize>) -> bool {
    let code = view.code.as_str();
    view.strings_in(value.clone()).any(|s| {
        without_scheme(&s.text).len() >= MIN_LITERAL
            && depth(&code[value.start..s.range.start]) == 0
            && !code[value.start..s.range.start].trim_end().ends_with('=')
            && !code[s.range.end.min(value.end)..value.end]
                .trim_start()
                .starts_with(['=', '!'])
    })
}

fn depth(code: &str) -> usize {
    code.bytes().fold(0usize, |depth, b| match b {
        b'(' | b'[' | b'{' => depth + 1,
        b')' | b']' | b'}' => depth.saturating_sub(1),
        _ => depth,
    })
}

/// The same-file code the names in `value` get their value from: the initializer of a binding,
/// everything assigned to it, and for `config.key` the `key` entries of the object and
/// everything assigned to that member.
fn sources(view: &CodeView<'_>, value: Range<usize>) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    let mut out = Vec::new();
    for name in view.identifiers_in(value.clone()) {
        for at in view.word_offsets(name) {
            // A member is read with its object.
            if !value.contains(&at) || is_member(code, at) {
                continue;
            }
            let bound = view
                .initializer_of(name)
                .into_iter()
                .chain(assigned(view, name, false));
            match member_after(code, at + name.len()) {
                None => out.extend(bound),
                Some(member) => {
                    for source in bound {
                        if code[source.clone()].trim_start().starts_with('{') {
                            out.extend(option_values(view, source, &[member]));
                        } else {
                            out.push(source);
                        }
                    }
                    out.extend(assigned(view, member, true));
                }
            }
        }
    }
    out
}

fn is_member(code: &str, at: usize) -> bool {
    let before = code[..at].trim_end();
    before.ends_with('.') && !before.ends_with("...")
}

/// The name after a `.` or `?.` that follows `end`.
fn member_after(code: &str, end: usize) -> Option<&str> {
    let after = code[end..].trim_start();
    let rest = after
        .strip_prefix("?.")
        .or_else(|| after.strip_prefix('.'))?;
    let rest = rest.trim_start();
    let end = rest.find(|c| !is_ident_char(c)).unwrap_or(rest.len());
    (end > 0).then_some(&rest[..end])
}

/// Every value the file assigns to the variable `name`, or to a member of that name
/// (`client.name = value`). A JSX attribute (`name={value}`) reads the same, up to its brace.
pub(super) fn assigned(view: &CodeView<'_>, name: &str, member: bool) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    view.word_offsets(name)
        .into_iter()
        .filter(|at| is_member(code, *at) == member)
        .filter_map(|at| {
            let value = code[at + name.len()..].trim_start().strip_prefix('=')?;
            if value.starts_with(['=', '>']) {
                return None;
            }
            let start = code.len() - value.len();
            let text = trimmed(view, start..statement_end(code.as_bytes(), start));
            let attribute = view
                .strings
                .iter()
                .find(|s| s.range.start == start)
                .map(|s| s.range.clone());
            attribute
                .or_else(|| object_at(view, text.start))
                .or(Some(start..text.end.max(start)))
        })
        .collect()
}

/// Whether the options object `object` settles a client as correct: written out whole, pointed at
/// the app's own server or the visitor's own computer, with no key or a stand-in for one. Any
/// other key, an auth header or a later write to the client's key or address leaves it open.
pub(super) fn keyless_client_of_own_server(view: &CodeView<'_>, object: Range<usize>) -> bool {
    let mut bases = top_level_values(view, object.clone(), &["baseURL"]);
    for http in top_level_values(view, object.clone(), &["httpOptions"]) {
        bases.extend(top_level_values(view, trimmed(view, http), &["baseUrl"]));
    }
    let [base] = bases.as_slice() else {
        return false;
    };
    let key_is_a_stand_in = option_values(view, object.clone(), &["apiKey", "authToken"])
        .into_iter()
        .all(|key| view.code[key].trim().is_empty());
    let written_later = ["apiKey", "authToken", "baseURL", "baseUrl"]
        .iter()
        .any(|member| !assigned(view, member, true).is_empty());
    is_own_address(view, base.clone())
        && key_is_a_stand_in
        && !written_later
        && gemini::is_plain_object(view, object.clone())
        && !carries_auth_header(view, object.clone())
        && !is_app_key(view, &[object], true)
}

/// Whether an address is the app's own server or the visitor's own computer: a literal path
/// (`/api/ai`), a literal localhost URL, or the page's own origin with a literal path after it.
fn is_own_address(view: &CodeView<'_>, value: Range<usize>) -> bool {
    let code: String = view.code[value.clone()]
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '$' | '{' | '}' | '+'))
        .collect();
    let text: String = view
        .strings_in(value)
        .map(|s| s.text.trim_matches('`'))
        .collect();
    let is_path = text.starts_with('/') && !text.starts_with("//") && !text.contains('\\');
    match code.as_str() {
        "" => is_path || is_this_computer(&text),
        "window.location.origin"
        | "location.origin"
        | "globalThis.location.origin"
        | "self.location.origin" => is_path,
        _ => false,
    }
}

fn is_this_computer(url: &str) -> bool {
    let Some(rest) = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .find_map(|host| url.strip_prefix(host))
    else {
        return false;
    };
    let after_port = rest.strip_prefix(':').map_or(rest, |port| {
        port.trim_start_matches(|c: char| c.is_ascii_digit())
    });
    after_port.is_empty() || after_port.starts_with('/')
}
