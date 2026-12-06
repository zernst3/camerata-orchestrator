//! `BrowserProviderChecker`: deterministic detection of `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`
//! (#371), a model provider key that ships to the browser because client code calls the provider
//! itself. Grounded in the OpenAI and Anthropic TypeScript SDK docs (the `dangerouslyAllowBrowser`
//! option), OWASP LLM02:2025, OWASP LLM10:2025 and CWE-522; see
//! `crates/rules/principles/ai-app/ai-app-no-browser-provider-calls-1.toml`.
//!
//! # The two cases
//!
//! 1. **The SDK switch.** `dangerouslyAllowBrowser: true` (or `= true`, or the option name
//!    quoted) in code. The SDKs refuse to run in a browser unless told to, so the switch is the
//!    code saying it means to: it is reported in any file that is not server code
//!    ([`runtime`](super::runtime)), at the switch's line. Only the literal `true` counts.
//! 2. **A direct call to a model host.** A `fetch` (`window.fetch` too) or axios call
//!    (`axios(`, `axios.get|post|put|patch|delete|head|options|request|create(`) in a file that
//!    runs in the browser, whose arguments hold a string literal naming a host from the reviewed
//!    provider table (`camerata_ai_detect::provider_host_in`, the table stack detection arms on)
//!    and an auth header: an `Authorization` key, or a string `Authorization`, `x-api-key`,
//!    `api-key` or `x-goog-api-key`. An identifier among the arguments is followed one step to
//!    its same-file `const`, `let` or `var` initializer, so `fetch(URL, { headers })` with both
//!    bound above counts. The finding is at the host literal's line, once per line. A fetch
//!    from a file whose runtime is not determined is not reported: a plain call says nothing
//!    about where it runs.
//!
//! # Not reported here
//!
//! - **The key itself.** A key read from a public-prefixed environment variable
//!   (`NEXT_PUBLIC_`, `VITE_`, `REACT_APP_`, `VUE_APP_`, `GATSBY_`, `PUBLIC_`) belongs to
//!   `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`; when the switch's constructor reads one (directly,
//!   or through a same-file binding), the switch's finding points to that rule instead of
//!   repeating it, and this checker reports nothing for the key. Hard-coded key literals stay
//!   with the secret rules.
//! - Comments and strings that only mention the switch or a host ([`CodeView`]), test code,
//!   vendored and built code, and a file the highlighter cannot read in its budget.
//! - A key in a URL query (`?key=`), a call through a wrapper the file does not show, an axios
//!   instance used after `axios.create`, and a host only a proxy knows: false negatives by
//!   design, stated in the rule's `qualifies`.

use std::collections::BTreeSet;
use std::ops::Range;

use camerata_ai_detect::provider_host_in;

use super::code::{word_boundary, CodeView};
use super::runtime::RepoRuntimes;
use super::{skipped_path, JS_TS_GLOBS};
use crate::ai_app::inventory::Runtime;
use crate::arch_checker::{
    matches_any_glob, ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH,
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
            let Some(view) = CodeView::new(path, content) else {
                continue;
            };
            let runtime = runtimes.runtime_of(path);
            let runtime = runtime.value();
            let server_code = matches!(runtime, Some(Runtime::Server | Runtime::EdgeFunction));
            if !server_code {
                out.extend(switch_findings(&view));
            }
            if runtime == Some(&Runtime::Browser) {
                out.extend(call_findings(&view));
            }
        }
        out
    }
}

/// The cheap pre-check before any parse: the switch's name, or a provider host, anywhere.
fn worth_reading(content: &str) -> bool {
    content.contains(BROWSER_SWITCH) || provider_host_in(content).is_some()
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

/// Whether `range` reads a public-prefixed environment variable, directly or through a
/// same-file binding one step away.
fn reads_public_env(view: &CodeView<'_>, range: Range<usize>) -> bool {
    let direct = |r: Range<usize>| {
        view.identifiers_in(r.clone())
            .iter()
            .any(|w| public_name(w))
            || view.strings_in(r).any(|s| public_name(&s.text))
    };
    direct(range.clone())
        || view
            .identifiers_in(range)
            .iter()
            .filter_map(|w| view.initializer_of(w))
            .any(direct)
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
            " The key itself is read from a public-prefixed environment variable, which is \
             reported under {RULE_PUBLIC_ENV_PREFIX} and not repeated here."
        ));
    }
    text
}

// ── Case 2: a direct call to a model host ───────────────────────────────────────────────────

fn call_findings(view: &CodeView<'_>) -> Vec<ArchViolation> {
    let mut hits: BTreeSet<(usize, String)> = BTreeSet::new();
    for args in call_arguments(view) {
        let followed: Vec<Range<usize>> = view
            .identifiers_in(args.clone())
            .iter()
            .filter_map(|w| view.initializer_of(w))
            .collect();
        let scopes: Vec<Range<usize>> = std::iter::once(args).chain(followed).collect();
        if !scopes.iter().any(|r| carries_auth_header(view, r.clone())) {
            continue;
        }
        let host = scopes.iter().find_map(|r| {
            view.strings_in(r.clone())
                .find_map(|s| provider_host_in(&s.text).map(|h| (view.line_of(s.range.start), h)))
        });
        if let Some(hit) = host {
            hits.insert(hit);
        }
    }
    let mut lines = BTreeSet::new();
    hits.into_iter()
        .filter(|(line, _)| lines.insert(*line))
        .map(|(line, host)| violation(view.path, line, call_message(&host)))
        .collect()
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

#[cfg(test)]
mod tests;
