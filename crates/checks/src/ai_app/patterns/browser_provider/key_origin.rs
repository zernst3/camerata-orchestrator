//! Whose key a browser client or request carries.
//!
//! `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` accuses only the app's own provider key. A key visitors
//! type in, a short-lived token the provider issued for the visitor and a client that talks to
//! the app's own server are correct, and a key the file does not trace is "not determined". So a
//! Defect needs the app's key in sight:
//!
//! - an environment variable the value reads ([`names_an_env_key`]),
//! - a constant or a setting imported from another file of the app ([`names_an_imported_key`]),
//! - a key written in the file: any literal but a known stand-in ([`STAND_INS`]),
//!
//! followed through what the file binds the name to ([`sources`], [`MAX_SOURCES`]). Everything
//! else is held for a person. A client is called correct only when its options are written out
//! whole, point at the app's own server or the visitor's own computer and carry a stand-in
//! ([`keyless_client_of_own_server`]).

use std::ops::Range;

use camerata_ai_detect::provider_host_in;

use super::super::code::{is_ident_char, CodeView};
use super::key_sources::{assigned, sources};
use super::shapes::trimmed;
use super::{
    carries_auth_header, gemini, option_values, public_name, top_level_values, with_bindings,
};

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

/// Literals that stand where a client insists on a key and that open nothing. Any other literal is
/// read as the app's key: the file does not say what it opens.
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

/// Modules that hold what the app is built with. A key imported from one ships with the app.
const SETTINGS_MODULES: &[&str] = &[
    "config",
    "configuration",
    "constants",
    "credentials",
    "env",
    "environment",
    "keys",
    "secrets",
    "settings",
];

/// Functions that only put a literal together or decode it.
const LITERAL_BUILDERS: &[&str] = &[
    "Buffer",
    "String",
    "atob",
    "concat",
    "decodeURIComponent",
    "from",
    "fromCharCode",
    "join",
    "replace",
    "reverse",
    "slice",
    "split",
    "toString",
    "trim",
    "window",
];

/// Whether any of the key values is the app's own key: read from the environment, imported from
/// the app's settings or written in the file. `own_base` says that the client names a base URL
/// that is no provider's, so a key that is public by design may be meant for that server.
pub(super) fn is_app_key(view: &CodeView<'_>, values: &[Range<usize>], own_base: bool) -> bool {
    let mut seen: Vec<Range<usize>> = Vec::new();
    let mut open: Vec<Range<usize>> = values.to_vec();
    while let Some(value) = open.pop() {
        if seen.contains(&value) || seen.len() >= MAX_SOURCES {
            continue;
        }
        if names_an_env_key(view, value.clone(), own_base)
            || names_an_imported_key(view, value.clone())
            || writes_a_key(view, value.clone())
            || writes_a_literal(view, value.clone())
            || builds_a_literal(view, value.clone())
        {
            return true;
        }
        open.extend(sources(view, value.clone()));
        seen.push(value);
    }
    false
}

/// Whether the options in `scope`, or a binding they name, give a base URL and none of them is a
/// provider's.
pub(super) fn names_an_own_base(view: &CodeView<'_>, scope: Range<usize>) -> bool {
    let bases = option_values(view, scope, &["baseURL", "baseUrl"]);
    !bases.is_empty()
        && !bases
            .into_iter()
            .flat_map(|base| with_bindings(view, base))
            .any(|part| {
                view.strings_in(part)
                    .any(|s| provider_host_in(&s.text).is_some())
            })
}

fn is_a_stand_in(text: &str) -> bool {
    let text = without_scheme(text);
    text.is_empty() || STAND_INS.iter().any(|s| text.eq_ignore_ascii_case(s))
}

/// Whether a literal anywhere in `value` has the shape of a real key.
fn writes_a_key(view: &CodeView<'_>, value: Range<usize>) -> bool {
    view.strings_in(value)
        .any(|s| !is_a_stand_in(&s.text) && looks_like_a_key(without_scheme(&s.text)))
}

/// Whether the code at `value` reads an environment variable that holds a key: a name with a
/// public prefix, or a name read from `process.env`, `import.meta.env` or `window.__ENV__`. When
/// the variable itself is the key, its name does not matter. Elsewhere in the value an address or
/// a setting is none. A key that is public by design (`VITE_SUPABASE_ANON_KEY`) is none for a
/// client of another server, and is one for a provider.
fn names_an_env_key(view: &CodeView<'_>, value: Range<usize>, own_base: bool) -> bool {
    let names = view.identifiers_in(value.clone());
    let reads_env = names
        .iter()
        .any(|name| name.trim_matches('_').eq_ignore_ascii_case("env"));
    let is_env_name = |name: &str| public_name(name) || (reads_env && is_constant_name(name));
    let is_public = |name: &str| own_base && is_publishable(name);
    names
        .into_iter()
        .chain(view.strings_in(value.clone()).map(|s| s.text.as_str()))
        .filter(|name| is_env_name(name) && !is_public(name))
        .any(|name| may_name_a_key(name) || is_the_value(view, value.clone(), name))
        || names_a_global_key(view, value)
}

/// Whether the name `name` in `value` is (or may be) the whole value: outside every bracket but a
/// template's `${}`, and no part of a condition.
fn is_the_value(view: &CodeView<'_>, value: Range<usize>, name: &str) -> bool {
    const FLAGS: &[&str] = &["DEV", "PROD", "SSR", "MODE", "NODE_ENV"];
    let code = view.code.as_str();
    !FLAGS.contains(&name)
        && view.word_offsets(name).into_iter().any(|at| {
            let after = code[at + name.len()..].trim_start();
            let in_condition = after.starts_with("==")
                || after.starts_with("!=")
                || after.starts_with("&&")
                || (after.starts_with('?') && !after.starts_with("??"));
            value.contains(&at)
                && !in_condition
                && depth(&code[value.start..at].replace("${", "  ")) == 0
        })
}

/// `window.OPENAI_API_KEY`: a constant that the app's own page sets.
fn names_a_global_key(view: &CodeView<'_>, value: Range<usize>) -> bool {
    let text = &view.code[value];
    ["window.", "globalThis."].iter().any(|global| {
        text.match_indices(global).any(|(at, _)| {
            let rest = &text[at + global.len()..];
            let end = rest.find(|c| !is_ident_char(c)).unwrap_or(rest.len());
            is_constant_name(&rest[..end]) && speaks_of_a_key(&rest[..end])
        })
    })
}

/// Whether `value` names a key that another file of the app writes: an imported constant
/// (`OPENAI_API_KEY`), or a key from a module of settings (`config.openaiKey`).
fn names_an_imported_key(view: &CodeView<'_>, value: Range<usize>) -> bool {
    let code = view.code.as_str();
    let names = view.identifiers_in(value.clone());
    names.iter().any(|name| {
        let Some((imported, module)) = import_of(view, name) else {
            return false;
        };
        let module = module.rsplit('/').next().unwrap_or(module);
        let module = module.split('.').next().unwrap_or(module);
        let is_settings = SETTINGS_MODULES.contains(&module.to_ascii_lowercase().as_str());
        let is_called = code[value.clone()]
            .match_indices(name)
            .any(|(at, _)| code[value.start + at + name.len()..].starts_with('('));
        let member_is_a_key = names.iter().any(|n| n != name && speaks_of_a_key(n));
        !is_called
            && ((is_constant_name(imported) && speaks_of_a_key(imported))
                || (is_settings && (speaks_of_a_key(imported) || member_is_a_key)))
    })
}

/// The name that an `import` of this file binds to `name`, and its module.
fn import_of<'v>(view: &'v CodeView<'_>, name: &'v str) -> Option<(&'v str, &'v str)> {
    let code = view.code.as_str();
    view.word_offsets("import").into_iter().find_map(|at| {
        let clause = &code[at + "import".len()..];
        let clause = &clause[..clause.find("from")?];
        if clause.contains([';', '(']) || clause.contains("import") {
            return None;
        }
        let entry = clause
            .split([',', '{', '}'])
            .map(str::trim)
            .find(|entry| entry.rsplit(char::is_whitespace).next() == Some(name))?;
        let module = view.strings.iter().find(|s| s.range.start > at)?;
        let imported = entry
            .trim_start_matches("type ")
            .split_whitespace()
            .next()?;
        Some((imported, module.text.as_str()))
    })
}

/// Whether a word of `name` says key, token or secret.
fn speaks_of_a_key(name: &str) -> bool {
    let mut words = String::new();
    let mut previous = ' ';
    for c in name.chars() {
        if c.is_uppercase() && previous.is_lowercase() {
            words.push('_');
        }
        words.extend(c.to_uppercase());
        previous = c;
    }
    words
        .split('_')
        .any(|word| KEY_PARTS.contains(&word.trim_end_matches('S')))
}

/// Whether `value` is a literal put together or decoded in place (`atob('...')`,
/// `['a', 'b'].join('')`): it holds text and no name but the functions that do so.
fn builds_a_literal(view: &CodeView<'_>, value: Range<usize>) -> bool {
    let names = view.identifiers_in(value.clone());
    !names.is_empty()
        && names.iter().all(|name| LITERAL_BUILDERS.contains(name))
        && view
            .strings_in(value)
            .map(|s| s.text.as_str())
            .any(|text| !is_a_stand_in(text) && text.len() > 1)
}

fn is_constant_name(name: &str) -> bool {
    name.len() > 1
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn may_name_a_key(name: &str) -> bool {
    has_part(name, KEY_PARTS) || !has_part(name, SETTING_PARTS)
}

/// A name whose value is public by design.
fn is_publishable(name: &str) -> bool {
    has_part(name, PUBLISHABLE_PARTS) && !has_part(name, PRIVATE_PARTS)
}

fn has_part(name: &str, parts: &[&str]) -> bool {
    name.to_ascii_uppercase()
        .split('_')
        .any(|part| parts.contains(&part))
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
            && !is_a_stand_in(&s.text)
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
        .all(|key| {
            view.code[key.clone()].trim().is_empty()
                && view.strings_in(key).all(|s| is_a_stand_in(&s.text))
        });
    let written_later = ["apiKey", "authToken", "baseURL", "baseUrl"]
        .iter()
        .any(|member| !assigned(view, member, true).is_empty());
    is_own_address(view, base.clone())
        && key_is_a_stand_in
        && !written_later
        && gemini::is_plain_object(view, object.clone())
        && has_only_known_options(view, object.clone())
        && !carries_auth_header(view, object.clone())
        && !is_app_key(view, &[object], true)
}

/// Whether every option of a client, `httpOptions` included, is one that holds no key beside the
/// ones that are read. `object` is one whole literal of plain entries.
fn has_only_known_options(view: &CodeView<'_>, object: Range<usize>) -> bool {
    const KNOWN: &[&str] = &[
        "apiKey",
        "authToken",
        "baseURL",
        "baseUrl",
        "dangerouslyAllowBrowser",
        "httpOptions",
        "maxRetries",
        "timeout",
    ];
    view.code[object]
        .replace("${", "") // the inside of a template is part of its value
        .split(['{', '}', ','])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .all(|entry| {
            entry
                .split_once(':')
                .is_some_and(|(name, _)| KNOWN.contains(&name.trim()))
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
