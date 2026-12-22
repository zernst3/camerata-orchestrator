//! `BrowserProviderChecker`: deterministic detection of `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`
//! (#371), a model provider key that ships to the browser because client code calls the provider
//! itself. Grounded in the OpenAI and Anthropic TypeScript SDK docs (the `dangerouslyAllowBrowser`
//! option), the Gemini JavaScript SDKs (#810), OWASP LLM02:2026, OWASP LLM06:2026 and CWE-522;
//! see `crates/rules/principles/ai-app/ai-app-no-browser-provider-calls-1.toml`.
//!
//! # The three cases
//!
//! 1. **The SDK switch.** `dangerouslyAllowBrowser: true` (or `= true`, or the option name
//!    quoted) in code. The SDKs refuse to run in a browser unless told to, so the switch is the
//!    code saying it means to: it is read in any file that is not server code
//!    ([`runtime`](super::runtime)), at the switch's line. Only the literal `true` counts.
//! 2. **A direct call to a model host.** A `fetch` (`window.fetch` too) or axios call
//!    (`axios(`, `axios.get|post|put|patch|delete|head|options|request|create(`) in a file that
//!    runs in the browser, whose destination holds a string literal naming a host from the
//!    reviewed provider table (`camerata_ai_detect::provider_host_in`, the table stack detection
//!    arms on) and whose arguments hold an auth header: an `Authorization` key, or a string
//!    `Authorization`, `x-api-key`, `api-key` or `x-goog-api-key`. The destination is the first
//!    argument (unless it is an options object) or a `url` or `baseURL` key at the top level of
//!    one of the call's options objects ([`option_parts`], #839), so a provider URL in the
//!    body of a call to the app's own endpoint is not a host, nor is a key of the same name
//!    nested in that body. An options argument is read through parentheses, casts, fallbacks,
//!    ternaries and `Object.assign` ([`shapes`], #1001); one with a part the file does not show
//!    is a `NotAssessed` row at the call when no shown part names a host. An identifier among the arguments is followed one step to its
//!    same-file `const`, `let` or `var` initializer, so `fetch(URL, { headers })` with both
//!    bound above counts. The finding is at the host
//!    literal's line, once per line. A call inside a `pages/` file's `getServerSideProps`,
//!    `getStaticProps` or `getStaticPaths` (typed, `satisfies` or wrapped in a call too) is
//!    server code and is skipped. The same call in a file whose runtime is not determined is
//!    never a Defect, since a plain call says nothing about where it runs, but it is not
//!    silent either: it is one `NotAssessed` row at the host line, with the reason the runtime
//!    is not determined.
//! 3. **A Gemini SDK client built with a key** (#810, [`gemini`]). The Gemini SDKs run in a
//!    browser with no switch, so the client itself is read: a Defect in browser code, nothing in
//!    server code, `NotAssessed` where the runtime is not determined and nothing for a client
//!    with no key. See that module for the import forms and the key.
//!
//! # Whose key it is ([`key_origin`])
//!
//! The rule accuses only the app's own key. Each case is a Defect when the file shows that key
//! (an environment variable or a key written in the code, followed through same-file bindings)
//! and is held for a person when it does not: a key visitors type in and a short-lived token the
//! provider issued are correct, and a prop or a state value doesn't say which it is. A client
//! written out whole that points at the app's own server or at the visitor's own computer with a
//! stand-in key is not reported. The switch in a file whose runtime is not determined is held
//! too, unless its key is read from a public-prefixed variable.
//!
//! A file worth reading (it names the switch, a provider host or a Gemini SDK) that the
//! highlighter cannot read within its limits (the run's highlight budget, line length and nesting
//! depth) is one `NotAssessed` row at line 1 whose message names why (#1023), unless it is
//! server code.
//!
//! # Files read beyond the globs (#945)
//!
//! The runtime decision reads each package's `package.json` and HTML entry, which are not
//! JavaScript or TypeScript. The full scan hands the checker every file; `camerata-check` and the
//! write-time gate collect files by [`JS_TS_GLOBS`], so [`ArchChecker::extra_interest_paths`] asks
//! for those files in every folder above each file the rule reads
//! ([`decision_paths_above`]), and the three read a Vite app's `src/` alike.
//!
//! # Not reported here
//!
//! - **The key itself.** A key read from a public-prefixed environment variable
//!   (`NEXT_PUBLIC_`, `VITE_`, `REACT_APP_`, `VUE_APP_`, `GATSBY_`, `PUBLIC_`) belongs to
//!   `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`; when the switch's constructor passes one as its
//!   `apiKey` (directly or through a same-file binding), the switch's finding points to that
//!   rule instead of repeating it, and this checker reports nothing for the key. Hard-coded key
//!   literals stay with the secret rules.
//! - Comments and strings that only mention the switch or a host ([`CodeView`]), test code and
//!   vendored or built code.
//! - A key in a URL query (`?key=`), a call through a wrapper the file does not show, an axios
//!   instance used after `axios.create`, a host only a proxy knows and a host built in a
//!   template literal from a constant (`${OPENAI_BASE}/v1/chat`): false negatives by design,
//!   stated in the rule's `qualifies`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use camerata_ai_detect::provider_host_in;

use self::key_origin::{is_app_key, keyless_client_of_own_server};
use super::code::{is_ident_char, word_boundary, CodeView, Unread};
use super::runtime::{decision_paths_above, RepoRuntimes, NOT_SHOWN};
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
    "EXPO_PUBLIC_",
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

    /// The `package.json` and the HTML entries above each JavaScript or TypeScript file the rule
    /// reads (#945), which the runtime decision reads to tell a single-page app (#786). Nothing
    /// when no file is worth reading, since `check` then reads nothing.
    fn extra_interest_paths(&self, files: &[(String, String)]) -> Vec<String> {
        let read: Vec<&(String, String)> = files
            .iter()
            .filter(|(path, _)| matches_any_glob(JS_TS_GLOBS, path))
            .filter(|(path, _)| !skipped_path(path) && !is_test_path(path))
            .collect();
        if !read.iter().any(|(_, content)| worth_reading(content)) {
            return Vec::new();
        }
        let have: BTreeSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        let dirs = read
            .iter()
            .map(|(path, _)| path.rsplit_once('/').map_or("", |(dir, _)| dir));
        decision_paths_above(dirs)
            .into_iter()
            .filter(|path| !have.contains(path.as_str()))
            .collect()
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
        let runtimes = RepoRuntimes::new(repo.files, &repo.highlight_budget);
        let mut out = Vec::new();
        for (path, content) in candidates {
            let fact = runtimes.runtime_of(path);
            let runtime = fact.value();
            let server_code = runtime.is_some_and(|r| r.is_server_side());
            let view = match CodeView::read(path, content, &repo.highlight_budget) {
                Ok(view) => view,
                Err(why) => {
                    // Worth reading but unreadable: what it holds is not known, so say so once.
                    if !server_code {
                        out.push(not_assessed(path, 1, unreadable_message(&why)));
                    }
                    continue;
                }
            };
            let reason = fact.reason().map_or(NOT_SHOWN, |r| r.as_str());
            if !server_code {
                let reason = runtime.is_none().then_some(reason);
                out.extend(switch_findings(&view, reason));
            }
            match runtime {
                Some(Runtime::Browser) => out.extend(call_findings(&view)),
                Some(_) => {}
                None => {
                    let hits = call_hits(&view);
                    out.extend(hits.hosts.into_iter().map(|(line, host, _)| {
                        not_assessed(path, line, undetermined_message(&host, reason))
                    }));
                    out.extend(unshown_rows(&view, hits.unshown));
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

/// `reason` is why the file's runtime is not determined, `None` for browser code.
fn switch_findings(view: &CodeView<'_>, reason: Option<&str>) -> Vec<ArchViolation> {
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
        let object = enclosing_object(view, name.start);
        if object
            .clone()
            .is_some_and(|o| keyless_client_of_own_server(view, o))
        {
            continue;
        }
        let line = view.line_of(name.start);
        if !lines.insert(line) {
            continue;
        }
        let call = enclosing_call(view, name.start);
        let public_key = call
            .clone()
            .is_some_and(|call| reads_public_env(view, call));
        let names_a_base = object
            .clone()
            .is_some_and(|o| !option_values(view, o, &["baseURL"]).is_empty());
        let app_key = is_app_key(view, &switch_keys(view, object, call), names_a_base);
        // The switch and a public-prefixed key both say the client is meant for the browser.
        out.push(if app_key && (reason.is_none() || public_key) {
            violation(view.path, line, switch_message(public_key))
        } else {
            held(view.path, line, switch_held_message(app_key, reason))
        });
    }
    out
}

/// The options that carry an SDK client's key.
const KEY_OPTIONS: &[&str] = &["apiKey", "authToken"];

/// The key values of the client the switch belongs to: those of the object that holds the
/// switch, else those of the constructor call and the bindings it names, else any in the file.
fn switch_keys(
    view: &CodeView<'_>,
    object: Option<Range<usize>>,
    call: Option<Range<usize>>,
) -> Vec<Range<usize>> {
    let keys_in = |scope: Range<usize>| {
        let mut keys = option_values(view, scope.clone(), KEY_OPTIONS);
        keys.extend(auth_header_values(view, scope));
        keys
    };
    let mut keys = object.map(keys_in).unwrap_or_default();
    if keys.is_empty() {
        keys = call
            .into_iter()
            .flat_map(|call| with_bindings(view, call))
            .flat_map(keys_in)
            .collect();
    }
    if keys.is_empty() {
        keys = keys_in(0..view.code.len());
    }
    for option in KEY_OPTIONS {
        keys.extend(key_origin::assigned(view, option, true));
    }
    keys
}

/// The object literal (or block) whose braces hold `at` directly.
fn enclosing_object(view: &CodeView<'_>, at: usize) -> Option<Range<usize>> {
    let bytes = view.code.as_bytes();
    let mut depth = 0usize;
    for i in (0..at).rev() {
        match bytes[i] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' if depth == 0 => return object_at(view, i),
            b'(' | b'[' | b'{' => depth -= 1,
            _ => {}
        }
    }
    None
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

/// The designs in which a key in the browser is correct, for a held row.
const WHOSE_KEY: &str = "It is correct if it is a key visitors type in for their own calls, a \
                         short-lived token the app's server had the provider issue, or a session \
                         for the app's own server.";

fn switch_held_message(app_key: bool, reason: Option<&str>) -> String {
    let what = match (app_key, reason) {
        (true, Some(reason)) => format!("but {reason}, so whether its key ships is not known."),
        _ => format!("and this file does not show whose key it holds. {WHOSE_KEY}"),
    };
    format!(
        "This AI SDK client is set to run in the browser (`{BROWSER_SWITCH}: true`), {what} If \
         the app's own key ships to visitors, every one of them can read it: move the model \
         call behind the app's own server endpoint, rotate any key that shipped and re-run the \
         inspection."
    )
}

// ── Case 2: a direct call to a model host ───────────────────────────────────────────────────

fn call_findings(view: &CodeView<'_>) -> Vec<ArchViolation> {
    let hits = call_hits(view);
    hits.hosts
        .into_iter()
        .map(|(line, host, app_key)| {
            if app_key {
                violation(view.path, line, call_message(&host))
            } else {
                held(view.path, line, call_held_message(&host))
            }
        })
        .chain(unshown_rows(view, hits.unshown))
        .collect()
}

/// What the fetch and axios calls of a file show.
struct CallHits {
    /// Each model host line a call with an auth header names, once per line, with the host and
    /// whether the header holds the app's own key ([`key_origin`]).
    hosts: Vec<(usize, String, bool)>,
    /// Each call line (once per line, none with a host hit) whose call carries an auth header
    /// and names no model host, but takes options through a fallback, a ternary or a merge with
    /// a part this file does not show (#1001), with that shape.
    unshown: Vec<(usize, shapes::Shape)>,
}

/// The model host lines a fetch or axios call with an auth header names, and the calls whose
/// options this file does not show in full ([`CallHits`]). The host is read only where the
/// request goes ([`destinations`]); the auth header anywhere in the call or a binding it names.
/// A call inside a `pages/` file's server data function is server code and skipped.
fn call_hits(view: &CodeView<'_>) -> CallHits {
    let server_bodies = server_data_bodies(view);
    let mut hits: BTreeMap<(usize, String), bool> = BTreeMap::new();
    let mut unshown: BTreeSet<(usize, shapes::Shape)> = BTreeSet::new();
    for args in call_arguments(view) {
        if server_bodies.iter().any(|body| body.contains(&args.start)) {
            continue;
        }
        let scopes = with_bindings(view, args.clone());
        if !scopes.iter().any(|r| carries_auth_header(view, r.clone())) {
            continue;
        }
        let parts = option_parts(view, args.clone());
        let host = destinations(view, args.clone(), &parts.objects)
            .into_iter()
            .find_map(|r| {
                view.strings_in(r).find_map(|s| {
                    provider_host_in(&s.text).map(|h| (view.line_of(s.range.start), h))
                })
            });
        match (host, parts.unshown) {
            (Some(hit), _) => {
                let keys: Vec<Range<usize>> = scopes
                    .iter()
                    .flat_map(|scope| auth_header_values(view, scope.clone()))
                    .collect();
                *hits.entry(hit).or_default() |= is_app_key(view, &keys, false);
            }
            (None, Some(shape)) => {
                unshown.insert((view.line_of(args.start), shape));
            }
            (None, None) => {}
        }
    }
    let mut lines = BTreeSet::new();
    let hosts: Vec<(usize, String, bool)> = hits
        .into_iter()
        .filter(|((line, _), _)| lines.insert(*line))
        .map(|((line, host), app_key)| (line, host, app_key))
        .collect();
    let unshown = unshown
        .into_iter()
        .filter(|(line, _)| lines.insert(*line))
        .collect();
    CallHits { hosts, unshown }
}

/// One Not assessed row per call whose options this file does not show in full (#1001).
fn unshown_rows(view: &CodeView<'_>, unshown: Vec<(usize, shapes::Shape)>) -> Vec<ArchViolation> {
    unshown
        .into_iter()
        .map(|(line, shape)| not_assessed(view.path, line, unshown_message(shape)))
        .collect()
}

/// Where a call's request goes: its first argument unless that is an options object (and a
/// same-file binding it names, one step, unless that is an object), and the value of a `url` or
/// `baseURL` key at the top level of one of the call's options objects ([`options_objects`]),
/// with the binding that value names, one step. A provider URL anywhere else (a request body, a
/// key of the same name nested in it) is data, not the destination (#839).
fn destinations(
    view: &CodeView<'_>,
    args: Range<usize>,
    options: &[Range<usize>],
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
    for object in options.iter().cloned() {
        for value in top_level_values(view, object, &["url", "baseURL"]) {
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

/// The options objects of the call whose argument range (parentheses included) is `args`, each
/// as the range of its braces ([`option_parts`]).
#[cfg(test)]
fn options_objects(view: &CodeView<'_>, args: Range<usize>) -> Vec<Range<usize>> {
    option_parts(view, args).objects
}

/// The options objects of the call whose argument range (parentheses included) is `args`, each
/// as the range of its braces, and whether a part of them is not shown in this file. An options
/// object is an argument that is an object literal or that names a same-file binding whose
/// initializer is one (one step, the name bare or cast: [`bound_name`]), read through
/// parentheses, an angle-bracket cast, a fallback, a ternary and an `Object.assign` merge
/// ([`shapes`], #1001); the object of each binding spread at the top level of one of those
/// (`{ ...defaults, headers }`, one step) is one too. An object inside an argument (a body built
/// with `JSON.stringify({ .. })`, a helper's own options) is not the call's.
///
/// Only an axios argument where the call takes its destination options ([`options_positions`])
/// can leave them unshown: a request body, a URL or a `fetch` init built from a value the file
/// does not show says nothing about where the request goes.
fn option_parts(view: &CodeView<'_>, args: Range<usize>) -> shapes::OptionParts {
    let positions = options_positions(view, args.start);
    let mut parts = shapes::OptionParts::default();
    for (index, arg) in arguments(view, args).into_iter().enumerate() {
        let mut own = shapes::OptionParts::default();
        shapes::read(view, arg, &mut own);
        parts.objects.extend(own.objects);
        if positions.contains(&index) && parts.unshown.is_none() {
            parts.unshown = own.unshown;
        }
    }
    let spread: Vec<Range<usize>> = parts
        .objects
        .iter()
        .flat_map(|object| top_level_spreads(view, object.clone()))
        .filter_map(|name| view.initializer_of(name))
        .filter_map(|init| object_of(view, init))
        .collect();
    parts.objects.extend(spread);
    parts
}

/// The arguments where the call whose `(` is at `open` may take its destination from options
/// (a `url` or `baseURL` key), by the documented signatures: `axios(config)` or
/// `axios(url, config)`, `axios.get|delete|head|options(url, config)`,
/// `axios.post|put|patch(url, data, config)` and `axios.request|create(config)`. None for
/// `fetch(input, init)`: `init` never carries the destination, only headers and a body, so an
/// `init` the file does not show cannot hide where the request goes (round 1 review of PR 1020).
fn options_positions(view: &CodeView<'_>, open: usize) -> &'static [usize] {
    let before = view.code[..open].trim_end();
    let name_start = before
        .rfind(|c: char| !is_ident_char(c))
        .map_or(0, |i| i + 1);
    match &before[name_start..] {
        "fetch" => &[],
        "axios" => &[0, 1],
        "get" | "delete" | "head" | "options" => &[1],
        "post" | "put" | "patch" => &[2],
        "request" | "create" => &[0],
        _ => &[],
    }
}

/// The binding an argument names: the argument is a bare identifier, or an identifier followed
/// by a type assertion (`request as AxiosRequestConfig`, `request satisfies AxiosRequestConfig`,
/// `request!`, `request! as AxiosRequestConfig`). Anything else after it (a property, a call, an
/// operator) makes the argument a value built from the binding, not the binding.
fn bound_name(text: &str) -> Option<&str> {
    let text = text.trim();
    let starts = text
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$');
    if !starts {
        return None;
    }
    let end = text.find(|c: char| !is_ident_char(c)).unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    let rest = rest.trim_start_matches('!').trim_start();
    let cast = ["as", "satisfies"].iter().any(|kw| {
        rest.strip_prefix(kw)
            .is_some_and(|after| after.starts_with(char::is_whitespace))
    });
    (rest.is_empty() || cast).then_some(name)
}

/// The argument ranges inside a call's parentheses, split at the commas outside any bracket.
fn arguments(view: &CodeView<'_>, args: Range<usize>) -> Vec<Range<usize>> {
    let bytes = view.code.as_bytes();
    let last = args.end.saturating_sub(1);
    let mut out = Vec::new();
    let mut start = args.start + 1;
    while start < last {
        let end = value_end(bytes, start).min(last);
        out.push(start..end);
        if bytes.get(end) != Some(&b',') {
            break;
        }
        start = end + 1;
    }
    out
}

/// The object literal an initializer holds (`{ .. }`, with any `as` or `satisfies` after it).
fn object_of(view: &CodeView<'_>, init: Range<usize>) -> Option<Range<usize>> {
    let text = &view.code[init.clone()];
    let trimmed = text.trim_start();
    if !trimmed.starts_with('{') {
        return None;
    }
    object_at(view, init.start + text.len() - trimmed.len())
}

/// The range of the object literal whose `{` is at `open`, up to the `}` that balances it (or
/// the end of the code when it never closes).
fn object_at(view: &CodeView<'_>, open: usize) -> Option<Range<usize>> {
    let bytes = view.code.as_bytes();
    (bytes.get(open) == Some(&b'{'))
        .then(|| open..closing(bytes, open, b'{', b'}').map_or(bytes.len(), |close| close + 1))
}

/// The bracket depth of `at` inside the object whose `{` starts `object`: 1 directly inside it.
fn depth_in(view: &CodeView<'_>, object: &Range<usize>, at: usize) -> usize {
    let mut depth = 0usize;
    for b in &view.code.as_bytes()[object.start..at] {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth
}

/// The values of the keys named `names` directly inside the object `object` ([`option_values`]
/// at bracket depth 1): a key of the same name in a nested object, array or call is not one.
fn top_level_values(
    view: &CodeView<'_>,
    object: Range<usize>,
    names: &[&str],
) -> Vec<Range<usize>> {
    // A value starts right after its key's `:` (or is the key, for `{ name }`), so its depth at
    // its start is its key's.
    option_values(view, object.clone(), names)
        .into_iter()
        .filter(|value| depth_in(view, &object, value.start) == 1)
        .collect()
}

/// The identifiers spread at the top level of the object `object` (`...name`).
fn top_level_spreads<'v>(view: &'v CodeView<'_>, object: Range<usize>) -> Vec<&'v str> {
    let code = view.code.as_str();
    code[object.clone()]
        .match_indices("...")
        .map(|(at, _)| object.start + at)
        .filter(|at| depth_in(view, &object, *at) == 1)
        .filter_map(|at| {
            let rest = &code[at + 3..];
            let name = rest.trim_start();
            let end = name.find(|c: char| !is_ident_char(c)).unwrap_or(name.len());
            let name = &name[..end];
            (!name.is_empty()).then_some(name)
        })
        .collect()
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

/// The values of the auth headers set in `range`: `Authorization: value`, `"x-api-key": value`
/// and the pair forms `["Authorization", value]` and `set("Authorization", value)`.
fn auth_header_values(view: &CodeView<'_>, range: Range<usize>) -> Vec<Range<usize>> {
    let bare: Vec<&str> = view
        .identifiers_in(range.clone())
        .into_iter()
        .filter(|w| w.eq_ignore_ascii_case("authorization"))
        .collect();
    let mut out = option_values(view, range.clone(), &bare);
    let bytes = view.code.as_bytes();
    out.extend(
        view.strings_in(range)
            .filter(|s| {
                AUTH_HEADERS
                    .iter()
                    .any(|h| s.text.trim().eq_ignore_ascii_case(h))
            })
            .filter_map(|s| {
                let rest =
                    view.code[s.range.end..].trim_start_matches([' ', '\n', '\r', '\t', ']']);
                let at = view.code.len() - rest.len();
                rest.starts_with([':', ',', '='])
                    .then(|| at + 1..value_end(bytes, at + 1))
            }),
    );
    out
}

fn call_held_message(host: &str) -> String {
    format!(
        "Browser code calls the model API at {host} with an auth header, and this file does not \
         show whose key it holds. {WHOSE_KEY} If it is the app's own key, every visitor can read \
         it: move the call behind the app's own server endpoint, rotate any key that shipped and \
         re-run the inspection."
    )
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

fn unshown_message(shape: shapes::Shape) -> String {
    format!(
        "Not assessed: this request carries an auth header, but its options come through {}, \
         and a part of them is a value this file does not show, so whether the request goes to \
         a model API is not known. If it does and this code runs in the browser, move the call \
         behind the app's own server endpoint, rotate any key that shipped and re-run the \
         inspection.",
        shape.phrase()
    )
}

fn unreadable_message(why: &Unread) -> String {
    format!(
        "Not assessed: this file could not be read within the highlighter's limits on time, line \
         length and nesting depth ({}), so whether it switches an AI SDK client on for the \
         browser, builds a Gemini SDK client with a key or calls a model API with an auth header \
         is not known. \
         Check it by hand, move any such call behind the app's own server endpoint, rotate any \
         key that shipped and re-run the inspection.",
        why.reason()
    )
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

/// A row held for a person: the file does not show whose key it is, or where the client runs.
fn held(path: &str, line: usize, message: String) -> ArchViolation {
    ArchViolation {
        grade: ViolationGrade::Review,
        ..violation(path, line, message)
    }
}

mod gemini;
mod key_origin;
mod shapes;

#[cfg(test)]
mod budget_tests;
#[cfg(test)]
mod destination_tests;
#[cfg(test)]
mod key_origin_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;
