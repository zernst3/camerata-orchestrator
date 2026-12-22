//! The browser rule's first case: `dangerouslyAllowBrowser` set to the literal `true`.

use std::collections::BTreeSet;
use std::ops::Range;

use super::super::code::{word_boundary, CodeView};
use super::key_origin::{assigned, is_app_key, keyless_client_of_own_server};
use super::{
    auth_header_values, enclosing_call, held, object_at, option_values, own_server_message,
    reads_public_env, violation, with_bindings, BROWSER_SWITCH, RULE_PUBLIC_ENV_PREFIX, WHOSE_KEY,
};
use crate::arch_checker::ArchViolation;

/// `reason` is why the file's runtime is not determined, `None` for browser code.
pub(super) fn findings(view: &CodeView<'_>, reason: Option<&str>) -> Vec<ArchViolation> {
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
        let line = view.line_of(name.start);
        if !lines.insert(line) {
            continue;
        }
        if object
            .clone()
            .is_some_and(|o| keyless_client_of_own_server(view, o))
        {
            let what = format!(
                "This AI SDK client is set to run in the browser (`{BROWSER_SWITCH}: true`)."
            );
            out.push(held(view.path, line, own_server_message(&what)));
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
        keys.extend(assigned(view, option, true));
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
