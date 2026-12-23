//! The browser rule's first case: `dangerouslyAllowBrowser` set to the literal `true`.

use std::collections::BTreeSet;
use std::ops::Range;

use super::super::code::{statement_end, word_boundary, CodeView};
use super::key_origin::{comes_from_outside, has_only_known_options, keyless_client_of_own_server};
use super::{
    auth_header_values, enclosing_call, held, object_at, option_values, own_server_message,
    reads_public_env, violation, BROWSER_SWITCH, RULE_PUBLIC_ENV_PREFIX, WHOSE_KEY,
};
use crate::arch_checker::ArchViolation;

/// The rows of a file that is no server code. The SDK asks for the switch only in a browser, so
/// the switch settles where the client runs.
pub(super) fn findings(view: &CodeView<'_>) -> Vec<ArchViolation> {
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
        if object.is_some_and(|o| key_is_from_outside(view, o)) {
            out.push(held(view.path, line, switch_held_message()));
            continue;
        }
        let public_key =
            enclosing_call(view, name.start).is_some_and(|call| reads_public_env(view, call));
        out.push(violation(view.path, line, switch_message(public_key)));
    }
    out
}

/// The options that carry an SDK client's key.
const KEY_OPTIONS: &[&str] = &["apiKey", "authToken"];

/// Whether the options `object` are written out whole and every key in them, or given to a client
/// later, comes from outside the file.
fn key_is_from_outside(view: &CodeView<'_>, object: Range<usize>) -> bool {
    let mut keys = option_values(view, object.clone(), KEY_OPTIONS);
    keys.extend(auth_header_values(view, object.clone()));
    for option in KEY_OPTIONS {
        keys.extend(later_values(view, option));
    }
    has_only_known_options(view, object) && comes_from_outside(view, &keys)
}

/// Every value the file sets the member `name` to (`client.name = value`).
fn later_values(view: &CodeView<'_>, name: &str) -> Vec<Range<usize>> {
    let code = view.code.as_str();
    view.word_offsets(name)
        .into_iter()
        .filter(|at| code[..*at].trim_end().ends_with('.'))
        .filter_map(|at| {
            let value = code[at + name.len()..].trim_start().strip_prefix('=')?;
            let start = code.len() - value.len();
            (!value.starts_with(['=', '>'])).then(|| start..statement_end(code.as_bytes(), start))
        })
        .collect()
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

fn switch_held_message() -> String {
    format!(
        "This AI SDK client is set to run in the browser (`{BROWSER_SWITCH}: true`), and this \
         file does not show whose key it holds. {WHOSE_KEY} If the app's own key ships to \
         visitors, every one of them can read it: move the model call behind the app's own server \
         endpoint, rotate any key that shipped and re-run the inspection."
    )
}
