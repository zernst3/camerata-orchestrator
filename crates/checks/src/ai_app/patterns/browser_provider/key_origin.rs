//! Whose key a browser client or request carries.
//!
//! `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` accuses the app's own provider key. A key visitors type in,
//! a short-lived token the provider issued for the visitor and a client that talks to the app's own
//! server are correct. So every key is the app's unless it is read whole:
//!
//! - It is **held for a person** when every part of it comes from outside the file, which the file
//!   then does not show ([`KeyReader`]).
//! - It is **called correct** only when the client's options are written out whole, point at the
//!   app's own server or the visitor's own computer and carry a stand-in
//!   ([`keyless_client_of_own_server`]).

use std::ops::Range;

use super::super::code::CodeView;
use super::key_sources::KeyReader;
use super::shapes::trimmed;
use super::{carries_auth_header, gemini, option_values, top_level_values};

/// Schemes an auth header puts before the key.
const SCHEMES: &[&str] = &["bearer", "basic", "token", "key", "api-key", "apikey"];

/// Literals that stand where a client insists on a key and that open nothing.
const STAND_INS: &[&str] = &[
    "dummy",
    "dummy-key",
    "empty",
    "lm-studio",
    "no-key",
    "no-key-required",
    "none",
    "not-needed",
    "not-used",
    "ollama",
    "placeholder",
    "sk-no-key-required",
    "unused",
];

/// The options that hold a client's key or address.
const KEY_AND_ADDRESS: &[&str] = &["apiKey", "authToken", "baseURL", "baseUrl"];

/// Whether every one of the key values, and there is one, is read whole and comes from outside the
/// file. Any other key counts as the app's.
pub(super) fn comes_from_outside(view: &CodeView<'_>, values: &[Range<usize>]) -> bool {
    !values.is_empty()
        && values
            .iter()
            .all(|value| KeyReader::new(view).reads(value.clone()))
}

fn is_a_stand_in(text: &str) -> bool {
    let text = without_scheme(text);
    text.is_empty() || STAND_INS.iter().any(|s| text.eq_ignore_ascii_case(s))
}

/// A header value without its scheme: `Bearer abc` is `abc`, `Bearer ` is empty.
pub(super) fn without_scheme(text: &str) -> &str {
    let text = text.trim();
    let (first, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    if SCHEMES.iter().any(|s| first.eq_ignore_ascii_case(s)) {
        rest.trim()
    } else {
        text
    }
}

/// Whether the options object `object` settles a client as correct: written out whole, pointed at
/// the app's own server or the visitor's own computer, with no key or a stand-in for one. The file
/// must not name a key, an address or an auth header anywhere else, for the client may get it later.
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
        .all(|key| {
            view.code[key.clone()].trim().is_empty()
                && view.strings_in(key).all(|s| is_a_stand_in(&s.text))
        });
    let named_elsewhere = KEY_AND_ADDRESS.iter().any(|name| {
        let quoted = view.strings.iter().filter(|s| s.text == *name);
        view.word_offsets(name)
            .into_iter()
            .chain(quoted.map(|s| s.range.start))
            .any(|at| !object.contains(&at))
    });
    is_own_address(view, base.clone())
        && key_is_a_stand_in
        && !named_elsewhere
        && has_only_known_options(view, object)
        && !carries_auth_header(view, 0..view.code.len())
}

/// Whether `object` is one whole literal and every option of the client in it, `httpOptions`
/// included, is one that holds no key beside the ones that are read.
pub(super) fn has_only_known_options(view: &CodeView<'_>, object: Range<usize>) -> bool {
    const KNOWN: &[&str] = &[
        "apiKey",
        "apiVersion",
        "authToken",
        "baseURL",
        "baseUrl",
        "dangerouslyAllowBrowser",
        "httpOptions",
        "maxRetries",
        "timeout",
    ];
    gemini::is_plain_object(view, object.clone())
        && view.code[object]
            .replace("${", "") // the inside of a template is part of its value
            .split(['{', '}', ','])
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .all(|entry| match entry.split_once(':') {
                Some((name, _)) => KNOWN.contains(&name.trim()),
                None => ["apiKey", "authToken"].contains(&entry),
            })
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
