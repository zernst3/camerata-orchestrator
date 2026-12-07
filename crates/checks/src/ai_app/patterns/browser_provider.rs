//! `BrowserProviderChecker`: deterministic detection of `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`
//! (#371), a model provider key that ships to the browser because client code calls the provider
//! itself. Grounded in the OpenAI and Anthropic TypeScript SDK docs (the `dangerouslyAllowBrowser`
//! option), the Gemini JavaScript SDKs (#810), OWASP LLM02:2025, OWASP LLM10:2025 and CWE-522;
//! see `crates/rules/principles/ai-app/ai-app-no-browser-provider-calls-1.toml`.
//!
//! # The three cases
//!
//! 1. **The SDK switch.** `dangerouslyAllowBrowser: true` (or `= true`, or the option name
//!    quoted) in code. The SDKs refuse to run in a browser unless told to, so the switch is the
//!    code saying it means to: it is reported in any file that is not server code
//!    ([`runtime`](super::runtime)), at the switch's line. Only the literal `true` counts.
//! 2. **A direct call to a model host.** A `fetch` (`window.fetch` too) or axios call
//!    (`axios(`, `axios.get|post|put|patch|delete|head|options|request|create(`) in a file that
//!    runs in the browser, whose destination holds a string literal naming a host from the
//!    reviewed provider table (`camerata_ai_detect::provider_host_in`, the table stack detection
//!    arms on) and whose arguments hold an auth header: an `Authorization` key, or a string
//!    `Authorization`, `x-api-key`, `api-key` or `x-goog-api-key`. The destination is the first
//!    argument (unless it is an options object) or a `url` or `baseURL` option, so a provider
//!    URL in the body of a call to the app's own endpoint is not a host. An identifier among the
//!    arguments is followed one step to its same-file `const`, `let` or `var` initializer, so
//!    `fetch(URL, { headers })` with both bound above counts. The finding is at the host
//!    literal's line, once per line. A call inside a `pages/` file's `getServerSideProps`,
//!    `getStaticProps` or `getStaticPaths` (typed, `satisfies` or wrapped in a call too) is
//!    server code and is skipped. The same call in a file whose runtime is not determined is
//!    never a Defect, since a plain call says nothing about where it runs, but it is not
//!    silent either: it is one `NotAssessed` row at the host line, with the reason the runtime
//!    is not determined.
//! 3. **A Gemini SDK client built with a key** (#810, [`gemini`]). The Gemini SDKs run in a
//!    browser with no switch, so the client itself is read: a Defect in browser code, nothing in
//!    server code, `NotAssessed` where the runtime is not determined, and nothing for a client
//!    with no key. See that module for the import forms and the key.
//!
//! A file worth reading (it names the switch, a provider host or a Gemini SDK) that the highlighter cannot
//! read within its limits (time, line length and nesting depth) is one `NotAssessed` row at
//! line 1, unless it is server code.
//!
//! # Not reported here
//!
//! - **The key itself.** A key read from a public-prefixed environment variable
//!   (`NEXT_PUBLIC_`, `VITE_`, `REACT_APP_`, `VUE_APP_`, `GATSBY_`, `PUBLIC_`) belongs to
//!   `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`; when the switch's constructor passes one as its
//!   `apiKey` (directly or through a same-file binding), the switch's finding points to that
//!   rule instead of repeating it, and this checker reports nothing for the key. Hard-coded key literals stay
//!   with the secret rules.
//! - Comments and strings that only mention the switch or a host ([`CodeView`]), test code and
//!   vendored or built code.
//! - A key in a URL query (`?key=`), a call through a wrapper the file does not show, an axios
//!   instance used after `axios.create`, a host only a proxy knows and a host built in a
//!   template literal from a constant (`${OPENAI_BASE}/v1/chat`): false negatives by design,
//!   stated in the rule's `qualifies`.

use std::collections::BTreeSet;
use std::ops::Range;

use camerata_ai_detect::provider_host_in;

use super::code::{word_boundary, CodeView};
use super::runtime::{RepoRuntimes, NOT_SHOWN};
use super::{skipped_path, JS_TS_GLOBS};
use crate::ai_app::inventory::Runtime;
use crate::arch_checker::{
    matches_any_glob, ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH,
    SEVERITY_INFO,
};
use crate::extract::paths::is_test_path;

pub const RULE_BROWSER_PROVIDER_CALLS: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";

/// The rule that owns a key read from a public-prefixed environment variable.
pub const RULE_PUBLIC_ENV_PREFIX: &str = "JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1";

const RULE_IDS: &[&str] = &[RULE_BROWSER_PROVIDER_CALLS];

/// The SDK option that lets a client run in a browser (OpenAI and Anthropic TypeScript SDKs,
/// confirmed against both READMEs on 2026-12-06).
pub const BROWSER_SWITCH: &str = "dangerouslyAllowBrowser";

/// The header names that carry a provider key, lowercase: `Authorization` (OpenAI, Anthropic,
/// most providers), `x-api-key` (Anthropic), `api-key` (Azure OpenAI), `x-goog-api-key`
/// (Gemini API).
pub const AUTH_HEADERS: &[&str] = &["authorization", "x-api-key", "api-key", "x-goog-api-key"];

/// The public prefixes `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1` lists.
pub const PUBLIC_ENV_PREFIXES: &[&str] = &[
    "NEXT_PUBLIC_",
    "VITE_",
    "REACT_APP_",
    "VUE_APP_",
    "GATSBY_",
    "PUBLIC_",
];

/// The axios methods that make (or configure) a request.
const AXIOS_METHODS: &[&str] = &[
    "get", "post", "put", "patch", "delete", "head", "options", "request", "create",
];

pub struct BrowserProviderChecker;

impl ArchChecker for BrowserProviderChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        JS_TS_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let candidates: Vec<&(String, String)> = repo
            .files
            .iter()
            .filter(|(path, _)| matches_any_glob(JS_TS_GLOBS, path))
            .filter(|(path, _)| !skipped_path(path) && !is_test_path(path))
            .filter(|(_, content)| worth_reading(content))
            .collect();
        if candidates.is_empty() {
            return Vec::new();
        }
        // Built only when a file may hold a finding: it follows imports across the repo.
        let runtimes = RepoRuntimes::new(repo.files);
        let mut out = Vec::new();
        for (path, content) in candidates {
            let fact = runtimes.runtime_of(path);
            let runtime = fact.value();
            let server_code = matches!(runtime, Some(Runtime::Server | Runtime::EdgeFunction));
            let Some(view) = CodeView::new(path, content) else {
                // Worth reading but unreadable: what it holds is not known, so say so once.
                if !server_code {
                    out.push(not_assessed(path, 1, unreadable_message()));
                }
                continue;
            };
            if !server_code {
                out.extend(switch_findings(&view));
            }
            let reason = fact.reason().map_or(NOT_SHOWN, |r| r.as_str());
            match runtime {
                Some(Runtime::Browser) => out.extend(call_findings(&view)),
                Some(_) => {}
                None => {
                    out.extend(call_hits(&view).into_iter().map(|(line, host)| {
                        not_assessed(path, line, undetermined_message(&host, reason))
                    }));
                }
            }
            out.extend(gemini::rows(&view, runtime.copied(), reason));
        }
        out
    }
}

/// The cheap pre-check before any parse: the switch's name, a provider host or a Gemini SDK
/// package or client class, anywhere.
fn worth_reading(content: &str) -> bool {
    content.contains(BROWSER_SWITCH)
        || provider_host_in(content).is_some()
        || gemini::names_a_gemini_sdk(content)
}

// ── Case 1: the SDK switch ──────────────────────────────────────────────────────────────────

fn switch_findings(view: &CodeView<'_>) -> Vec<ArchViolation> {
    let names = view
        .word_offsets(BROWSER_SWITCH)
        .into_iter()
        .map(|at| at..at + BROWSER_SWITCH.len())
        .chain(
            view.strings
                .iter()
                .filter(|s| s.text == BROWSER_SWITCH)
                .map(|s| s.range.clone()),
        );
    let mut lines = BTreeSet::new();
    let mut out = Vec::new();
    for name in names {
        if !set_to_true(&view.code, name.end) {
            continue;
        }
        let line = view.line_of(name.start);
        if !lines.insert(line) {
            continue;
        }
        let public_key =
            enclosing_call(view, name.start).is_some_and(|call| reads_public_env(view, call));
        out.push(violation(view.path, line, switch_message(public_key)));
    }
    out
}

/// Whether the code after an option name sets it to the literal `true` (`: true` or
/// `= true`, never `==`).
fn set_to_true(code: &str, after_name: usize) -> bool {
    let rest = code[after_name..].trim_start();
    let value = match rest.as_bytes() {
        [b':', ..] => &rest[1..],
        [b'=', next, ..] if *next != b'=' => &rest[1..],
        _ => return false,
    };
    let value = value.trim_start();
    let start = code.len() - value.len();
    value.starts_with("true") && word_boundary(code, start, start + 4)
}

/// The call whose parentheses hold `at` (the constructor the switch is an option of).
fn enclosing_call(view: &CodeView<'_>, at: usize) -> Option<Range<usize>> {
    let open = view.enclosing_paren(at)?;
    let close = view.closing_paren(open).unwrap_or(view.code.len() - 1);
    Some(open..close + 1)
}

/// Whether the key the call at `range` passes reads a public-prefixed environment variable: the
/// value of an `apiKey` option (or the shorthand `{ apiKey }`) in the call or in a same-file
/// binding the call names, directly or through a same-file binding one step away. Any other
/// option (a proxy URL, a model name) is not the key, so it never decides the pointer.
fn reads_public_env(view: &CodeView<'_>, range: Range<usize>) -> bool {
    with_bindings(view, range)
        .into_iter()
        .flat_map(|scope| option_values(view, scope, &["apiKey"]))
        .any(|value| key_reads_public_env(view, value))
}

/// Whether a key's value reads a public-prefixed environment variable, directly or through a
/// same-file binding one step away.
fn key_reads_public_env(view: &CodeView<'_>, value: Range<usize>) -> bool {
    let direct = |r: Range<usize>| {
        view.identifiers_in(r.clone())
            .iter()
            .any(|w| public_name(w))
            || view.strings_in(r).any(|s| public_name(&s.text))
    };
    direct(value.clone())
        || view
            .identifiers_in(value)
            .iter()
            .filter_map(|w| view.initializer_of(w))
            .any(direct)
}

/// `range` and the initializer of every same-file binding an identifier in it names, one step.
fn with_bindings(view: &CodeView<'_>, range: Range<usize>) -> Vec<Range<usize>> {
    let followed: Vec<Range<usize>> = view
        .identifiers_in(range.clone())
        .iter()
        .filter_map(|w| view.initializer_of(w))
        .collect();
    std::iter::once(range).chain(followed).collect()
}

/// The value ranges of the object options named `names` inside `scope`: `name: value` with the
/// name bare or quoted, up to the `,` or closing bracket that ends the value, or the name itself
/// for the shorthand `{ name }`.
fn option_values(view: &CodeView<'_>, scope: Range<usize>, names: &[&str]) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    let mut out = Vec::new();
    for name in names {
        let bare = view
            .word_offsets(name)
            .into_iter()
            .filter(|at| scope.contains(at))
            .map(|at| (at..at + name.len(), true));
        let quoted = view
            .strings_in(scope.clone())
            .filter(|s| s.text == *name)
            .map(|s| (s.range.clone(), false));
        for (key, is_bare) in bare.chain(quoted) {
            let rest = code[key.end..].trim_start();
            let at = code.len() - rest.len();
            match rest.as_bytes().first() {
                Some(b':') => out.push(at + 1..value_end(code.as_bytes(), at + 1)),
                Some(b',' | b'}') if is_bare => out.push(key),
                _ => {}
            }
        }
    }
    out
}

/// The end of an option value that starts at `start`: the first `,` or `;` outside any bracket,
/// or the bracket that closes the object the value is in.
fn value_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0usize;
    for (i, b) in bytes.iter().enumerate().skip(start) {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return i,
            b')' | b']' | b'}' => depth -= 1,
            b',' | b';' if depth == 0 => return i,
            _ => {}
        }
    }
    bytes.len()
}

fn public_name(name: &str) -> bool {
    PUBLIC_ENV_PREFIXES.iter().any(|p| name.starts_with(p))
}

fn switch_message(public_key: bool) -> String {
    let mut text = format!(
        "This AI SDK client is set to run in the browser (`{BROWSER_SWITCH}: true`). The SDK \
         blocks browser use by default because every visitor can then read the key it sends, \
         spend on it and call the model as the app. Move the model call behind the app's own \
         server endpoint, rotate any key that shipped and re-run the inspection."
    );
    if public_key {
        text.push_str(&format!(
            " The key itself is read from a public-prefixed environment variable, which \
             {RULE_PUBLIC_ENV_PREFIX} covers, so it is not repeated here."
        ));
    }
    text
}

// ── Case 2: a direct call to a model host ───────────────────────────────────────────────────

fn call_findings(view: &CodeView<'_>) -> Vec<ArchViolation> {
    call_hits(view)
        .into_iter()
        .map(|(line, host)| violation(view.path, line, call_message(&host)))
        .collect()
}

/// Each model host line a fetch or axios call with an auth header names, once per line, with
/// the host. The host is read only where the request goes ([`destinations`]); the auth header
/// anywhere in the call or a binding it names. A call inside a `pages/` file's server data
/// function is server code and skipped.
fn call_hits(view: &CodeView<'_>) -> Vec<(usize, String)> {
    let server_bodies = server_data_bodies(view);
    let mut hits: BTreeSet<(usize, String)> = BTreeSet::new();
    for args in call_arguments(view) {
        if server_bodies.iter().any(|body| body.contains(&args.start)) {
            continue;
        }
        let scopes = with_bindings(view, args.clone());
        if !scopes.iter().any(|r| carries_auth_header(view, r.clone())) {
            continue;
        }
        let host = destinations(view, args, &scopes).into_iter().find_map(|r| {
            view.strings_in(r)
                .find_map(|s| provider_host_in(&s.text).map(|h| (view.line_of(s.range.start), h)))
        });
        if let Some(hit) = host {
            hits.insert(hit);
        }
    }
    let mut lines = BTreeSet::new();
    hits.into_iter()
        .filter(|(line, _)| lines.insert(*line))
        .collect()
}

/// Where a call's request goes: its first argument unless that is an options object (and a
/// same-file binding it names, one step, unless that is an object), and the value of a `url` or
/// `baseURL` option in the call or a binding it names (and the binding that value names, one
/// step). A provider URL anywhere else (a request body) is data, not the destination.
fn destinations(
    view: &CodeView<'_>,
    args: Range<usize>,
    scopes: &[Range<usize>],
) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    let is_object = |r: &Range<usize>| code[r.clone()].trim_start().starts_with('{');
    let mut out = Vec::new();
    let first = args.start + 1..value_end(code.as_bytes(), args.start + 1);
    if !is_object(&first) {
        out.extend(
            view.identifiers_in(first.clone())
                .iter()
                .filter_map(|w| view.initializer_of(w))
                .filter(|r| !is_object(r)),
        );
        out.insert(0, first);
    }
    for scope in scopes {
        for value in option_values(view, scope.clone(), &["url", "baseURL"]) {
            out.extend(
                view.identifiers_in(value.clone())
                    .iter()
                    .filter_map(|w| view.initializer_of(w)),
            );
            out.push(value);
        }
    }
    out
}

/// The Next.js pages-router functions that run only on the server and are removed from the
/// client bundle.
pub const SERVER_DATA_FUNCTIONS: &[&str] =
    &["getServerSideProps", "getStaticProps", "getStaticPaths"];

/// The server ranges of the [`SERVER_DATA_FUNCTIONS`] a `pages/` file defines, with or without
/// `export`, `async` and types. For `const`, `let` or `var` it is the whole initializer
/// ([`CodeView::initializer_of`]), so a typed binding (`GetServerSideProps<{ .. }>`), a
/// `satisfies` and a wrapper call (`withIronSessionSsr(async (ctx) => { .. })`) are covered in
/// one move. For `function` it is the body after the parameters and any return type
/// ([`function_body_after`]). Only a definition counts, never a call. Empty for a file outside
/// `pages/`. A shape not found here leaves its call read as browser code: a false finding,
/// never a missed one.
fn server_data_bodies(view: &CodeView<'_>) -> Vec<Range<usize>> {
    let in_pages = view
        .path
        .to_ascii_lowercase()
        .split('/')
        .rev()
        .skip(1)
        .any(|dir| dir == "pages");
    if !in_pages {
        return Vec::new();
    }
    let code = view.code.as_str();
    let mut out = Vec::new();
    for name in SERVER_DATA_FUNCTIONS {
        for at in view.word_offsets(name) {
            let before = code[..at].trim_end();
            let keyword = ["function", "const", "let", "var"].into_iter().find(|kw| {
                before.ends_with(kw) && word_boundary(code, before.len() - kw.len(), before.len())
            });
            let range = match keyword {
                None => None,
                Some("function") => function_body_after(view, at + name.len()),
                Some(_) => view.initializer_of(name).filter(|r| r.start > at),
            };
            out.extend(range);
        }
    }
    out
}

/// The body of a function declaration whose name ends at `from`: past any type parameters
/// (`<..>`) and the parameter list, the first `{ .. }` block that is not part of a return type.
/// A `{` right after `:`, `<`, `|`, `&` or `,` is a type literal (`Promise<{ props: P }>`,
/// `(): { props: P }`) and is skipped whole. `None` when a `;` ends the declaration first (an
/// overload) or a bracket never closes.
fn function_body_after(view: &CodeView<'_>, from: usize) -> Option<Range<usize>> {
    let code = view.code.as_str();
    let bytes = code.as_bytes();
    let past_space = |at: usize| at + (code[at..].len() - code[at..].trim_start().len());
    let mut open = past_space(from);
    if bytes.get(open) == Some(&b'<') {
        open = past_space(closing(bytes, open, b'<', b'>')? + 1);
    }
    if bytes.get(open) != Some(&b'(') {
        return None;
    }
    let mut i = view.closing_paren(open)?;
    let mut last = b')';
    while i < bytes.len() {
        match bytes[i] {
            b';' => return None,
            b'{' => {
                let close = closing(bytes, i, b'{', b'}')?;
                if !matches!(last, b':' | b'<' | b'|' | b'&' | b',') {
                    return Some(i..close + 1);
                }
                i = close;
            }
            _ => {}
        }
        if !bytes[i].is_ascii_whitespace() {
            last = bytes[i];
        }
        i += 1;
    }
    None
}

/// The offset of the `close` that balances the `open` at `at`, or `None` when it never closes.
fn closing(bytes: &[u8], at: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0usize;
    for (i, b) in bytes.iter().enumerate().skip(at) {
        if *b == open {
            depth += 1;
        } else if *b == close {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// The argument range (parentheses included) of every fetch and axios call in the code.
fn call_arguments(view: &CodeView<'_>) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    let mut out = Vec::new();
    for (word, method_needed) in [("fetch", false), ("axios", true)] {
        for at in view.word_offsets(word) {
            if method_needed && code[..at].trim_end().ends_with('.') {
                continue; // `x.axios` is not the axios module
            }
            let mut rest = code[at + word.len()..].trim_start();
            if method_needed {
                if let Some(after_dot) = rest.strip_prefix('.') {
                    let after_dot = after_dot.trim_start();
                    let end = after_dot
                        .find(|c: char| !c.is_alphanumeric())
                        .unwrap_or(after_dot.len());
                    if !AXIOS_METHODS.contains(&&after_dot[..end]) {
                        continue;
                    }
                    rest = after_dot[end..].trim_start();
                }
            }
            if !rest.starts_with('(') {
                continue;
            }
            let open = code.len() - rest.len();
            let close = view.closing_paren(open).unwrap_or(code.len() - 1);
            out.push(open..close + 1);
        }
    }
    out
}

/// Whether `range` sets an auth header: an `Authorization` key in code, or a string naming one
/// of [`AUTH_HEADERS`].
fn carries_auth_header(view: &CodeView<'_>, range: Range<usize>) -> bool {
    view.identifiers_in(range.clone())
        .iter()
        .any(|w| w.eq_ignore_ascii_case("authorization"))
        || view.strings_in(range).any(|s| {
            AUTH_HEADERS
                .iter()
                .any(|h| s.text.trim().eq_ignore_ascii_case(h))
        })
}

fn call_message(host: &str) -> String {
    format!(
        "Browser code calls the model API at {host} with an auth header, so the key ships to \
         every visitor, who can read it, spend on it and call the model as the app. Move the call \
         behind the app's own server endpoint, rotate any key that shipped and re-run the \
         inspection."
    )
}

fn undetermined_message(host: &str, reason: &str) -> String {
    format!(
        "Not assessed: a request to the model API at {host} carries an auth header, but {reason}, \
         so whether the key ships to every visitor is not known. If this file runs in the \
         browser, move the call behind the app's own server endpoint, rotate any key that \
         shipped and re-run the inspection."
    )
}

fn unreadable_message() -> String {
    "Not assessed: this file could not be read within the highlighter's limits on time, line \
     length and nesting depth, so whether it switches an AI SDK client on for the browser, \
     builds a Gemini SDK client with a key or calls a model API with an auth header is not \
     known. \
     Check it by hand, move any such call behind the app's own server endpoint, rotate any key \
     that shipped and re-run the inspection."
        .to_string()
}

/// A Not assessed row: the rule could not decide here, so the coverage statement says so
/// instead of the rule reading as clean.
fn not_assessed(path: &str, line: usize, message: String) -> ArchViolation {
    ArchViolation {
        grade: ViolationGrade::NotAssessed,
        rule_id: RULE_BROWSER_PROVIDER_CALLS.to_string(),
        file: path.to_string(),
        line,
        object: None,
        message,
        severity: SEVERITY_INFO,
    }
}

fn violation(path: &str, line: usize, message: String) -> ArchViolation {
    ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_BROWSER_PROVIDER_CALLS.to_string(),
        file: path.to_string(),
        line,
        object: None,
        message,
        severity: SEVERITY_HIGH,
    }
}

mod gemini;

#[cfg(test)]
mod tests;
