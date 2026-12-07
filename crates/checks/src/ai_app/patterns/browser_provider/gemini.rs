//! The browser rule's third case (#810): a Gemini SDK client built with a key in code that runs
//! in the browser.
//!
//! The OpenAI and Anthropic SDKs refuse a browser unless `dangerouslyAllowBrowser` is set, which
//! the rule's first case reads. The Gemini SDKs have no such switch: the `@google/genai` README
//! lists the browser as "Supported, with an API key", with initialization "identical" to
//! Node.js, and the older `@google/generative-ai` (`constructor(public apiKey: string)`, no
//! browser condition and no switch) runs there too. So a Gemini client with a key in browser
//! code is the same defect with nothing in the code saying so, and this case reads the client
//! itself. Confirmed against the `@google/genai` README and the older package's source and
//! `package.json` on 2026-12-07; see the rule's sources.
//!
//! # What is read
//!
//! - **The client.** `new GoogleGenAI(..)` (`@google/genai`) and `new GoogleGenerativeAI(..)`
//!   (`@google/generative-ai`), by their class names, by a local name a named import or a
//!   destructuring `require` or `import()` gives them (`{ GoogleGenAI as Gemini }`,
//!   `{ GoogleGenAI: Gemini }`), or through a namespace, default or whole-module binding of
//!   either package (`import * as genai`, `import genai from`, `const genai = require(..)`,
//!   then `new genai.GoogleGenAI(..)`). Code tokens only ([`CodeView`]): a comment or a string
//!   that mentions the client is never read.
//! - **The key.** `GoogleGenAI` takes an options object: an `apiKey` option (bare, quoted or
//!   shorthand) in the call or a same-file binding it names, one step, is a key. With no
//!   `apiKey`, an empty call, an object literal without a spread or a same-file binding to one
//!   is settled as no key; anything else (a parameter, a spread, a call, an import) is options
//!   the file does not show. `GoogleGenerativeAI` takes the key as its first argument, so any
//!   argument but an empty string is a key.
//!
//! # The grades, with exactly the rule's runtime decisions ([`runtime`](super::super::runtime))
//!
//! - Browser code, a key: a Defect at the constructor's first line. When the key reads a
//!   public-prefixed variable the finding points to `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`
//!   instead of repeating it, as the switch's finding does.
//! - Browser code, options the file does not show: `NotAssessed` at the constructor, saying so.
//! - Server code (an edge function too), or inside a `pages/` file's server data function:
//!   nothing.
//! - A file whose runtime is not determined, a key or options not shown: `NotAssessed` at the
//!   constructor, with the reason the runtime is not determined. Never a Defect: unlike the
//!   switch, a client says nothing about where it runs.
//! - **No key: nothing, in any file.** A client with no key holds nothing to steal, and in a
//!   browser the SDK has no server environment to read one from (`@google/genai` reads
//!   `GEMINI_API_KEY` and `GOOGLE_API_KEY` in Node.js only), so it either fails or talks to an
//!   endpoint the app controls, such as its own proxy (`httpOptions.baseUrl`).

use std::collections::BTreeSet;
use std::ops::Range;

use super::{
    key_reads_public_env, not_assessed, option_values, server_data_bodies, value_end, violation,
    with_bindings, RULE_PUBLIC_ENV_PREFIX,
};
use crate::ai_app::inventory::Runtime;
use crate::ai_app::patterns::code::{word_boundary, CodeView};
use crate::arch_checker::ArchViolation;

/// The Gemini JavaScript SDK packages: the current `@google/genai` and the older
/// `@google/generative-ai` (archived, still installed).
pub const GEMINI_PACKAGES: &[&str] = &["@google/genai", "@google/generative-ai"];

/// The client class of `@google/genai`: its key is the `apiKey` option.
pub const GENAI_CLIENT: &str = "GoogleGenAI";

/// The client class of `@google/generative-ai`: its key is the first argument.
pub const LEGACY_CLIENT: &str = "GoogleGenerativeAI";

const CLIENTS: &[&str] = &[GENAI_CLIENT, LEGACY_CLIENT];

/// The cheap pre-check: the file names a Gemini SDK package or client class.
pub(super) fn names_a_gemini_sdk(content: &str) -> bool {
    GEMINI_PACKAGES
        .iter()
        .chain(CLIENTS)
        .any(|name| content.contains(name))
}

/// What a client's constructor shows about its key.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    /// A key, at these value ranges.
    Shown(Vec<Range<usize>>),
    /// Settled: no key.
    Absent,
    /// The options come from code this file does not show.
    NotShown,
}

/// One Gemini client construction.
#[derive(Debug)]
struct Client {
    line: usize,
    class: &'static str,
    key: Key,
}

/// The rows for the Gemini clients in a file, given where it runs (`None`: not determined, for
/// `reason`). Server code has none.
pub(super) fn rows(
    view: &CodeView<'_>,
    runtime: Option<Runtime>,
    reason: &str,
) -> Vec<ArchViolation> {
    let browser = match runtime {
        Some(Runtime::Browser) => true,
        Some(Runtime::Server | Runtime::EdgeFunction) => return Vec::new(),
        None => false,
    };
    let mut lines = BTreeSet::new();
    let mut out = Vec::new();
    for client in clients(view) {
        if client.key == Key::Absent || !lines.insert(client.line) {
            continue;
        }
        let row = match (&client.key, browser) {
            (Key::Shown(values), true) => {
                let public = values.iter().any(|v| key_reads_public_env(view, v.clone()));
                violation(view.path, client.line, defect_message(client.class, public))
            }
            (Key::NotShown, true) => not_assessed(
                view.path,
                client.line,
                options_not_shown_message(client.class),
            ),
            (key, false) => not_assessed(
                view.path,
                client.line,
                undetermined_message(client.class, matches!(key, Key::Shown(_)), reason),
            ),
            (Key::Absent, true) => continue,
        };
        out.push(row);
    }
    out
}

/// Every Gemini client constructed in the file, outside a `pages/` server data function.
fn clients(view: &CodeView<'_>) -> Vec<Client> {
    let bindings = import_bindings(view);
    let server_bodies = server_data_bodies(view);
    let code = view.code.as_str();
    let mut out = Vec::new();
    for at in view.word_offsets("new") {
        if server_bodies.iter().any(|body| body.contains(&at)) {
            continue;
        }
        let rest = code[at + 3..].trim_start();
        let path_len = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$' || c == '.'))
            .unwrap_or(rest.len());
        let path = &rest[..path_len];
        let Some(class) = bindings.class_of(path) else {
            continue;
        };
        let after = rest[path_len..].trim_start();
        if !after.starts_with('(') {
            continue;
        }
        let open = code.len() - after.len();
        let close = view.closing_paren(open).unwrap_or(code.len() - 1);
        let args = open..close + 1;
        let key = if class == GENAI_CLIENT {
            options_key(view, args)
        } else {
            positional_key(view, args)
        };
        out.push(Client {
            line: view.line_of(at),
            class,
            key,
        });
    }
    out
}

// ── The key ─────────────────────────────────────────────────────────────────────────────────

/// The first argument's range inside a call's parentheses.
fn first_argument(view: &CodeView<'_>, args: &Range<usize>) -> Range<usize> {
    let start = (args.start + 1).min(view.code.len());
    let end = value_end(view.code.as_bytes(), start).min(args.end.saturating_sub(1).max(start));
    start..end
}

/// Whether a range holds nothing: no code and no string literal with text (`""` is empty).
fn is_empty(view: &CodeView<'_>, range: &Range<usize>) -> bool {
    view.code[range.clone()].trim().is_empty()
        && view.strings_in(range.clone()).all(|s| s.text.is_empty())
}

/// `GoogleGenAI`: an `apiKey` option in the call or a same-file binding it names.
fn options_key(view: &CodeView<'_>, args: Range<usize>) -> Key {
    let values: Vec<Range<usize>> = with_bindings(view, args.clone())
        .into_iter()
        .flat_map(|scope| option_values(view, scope, &["apiKey"]))
        .collect();
    if !values.is_empty() {
        return Key::Shown(values);
    }
    let first = first_argument(view, &args);
    if is_empty(view, &first) {
        return Key::Absent;
    }
    let code = view.code.as_str();
    let plain_object = |r: Range<usize>| {
        let text = code[r].trim();
        text.starts_with('{') && !text.contains("...")
    };
    let text = code[first.clone()].trim();
    let single_identifier = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$');
    let settled = if single_identifier {
        view.initializer_of(text).is_some_and(plain_object)
    } else {
        plain_object(first)
    };
    if settled {
        Key::Absent
    } else {
        Key::NotShown
    }
}

/// `GoogleGenerativeAI`: the first argument is the key.
fn positional_key(view: &CodeView<'_>, args: Range<usize>) -> Key {
    let first = first_argument(view, &args);
    if is_empty(view, &first) {
        Key::Absent
    } else {
        Key::Shown(vec![first])
    }
}

// ── The imports ─────────────────────────────────────────────────────────────────────────────

/// The names a file gives the Gemini clients and packages.
#[derive(Debug, Default)]
struct Bindings {
    /// A local name for a client class (a named import, aliased or not, or a destructured
    /// `require` or `import()`), with the class.
    classes: Vec<(String, &'static str)>,
    /// A local name for a whole package (namespace, default or whole-module binding).
    namespaces: Vec<String>,
}

impl Bindings {
    /// The client class a `new` target names: a class name or a local name for one, or
    /// `namespace.Class`.
    fn class_of(&self, path: &str) -> Option<&'static str> {
        match path.split_once('.') {
            None => CLIENTS.iter().copied().find(|c| *c == path).or_else(|| {
                self.classes
                    .iter()
                    .find(|(local, _)| local == path)
                    .map(|(_, class)| *class)
            }),
            Some((namespace, member)) => {
                let known = self.namespaces.iter().any(|n| n == namespace);
                CLIENTS.iter().copied().find(|c| known && *c == member)
            }
        }
    }

    fn add_named(&mut self, imported: &str, local: &str) {
        if let Some(class) = CLIENTS.iter().copied().find(|c| *c == imported) {
            if is_identifier(local) {
                self.classes.push((local.to_string(), class));
            }
        }
    }

    fn add_namespace(&mut self, local: &str) {
        if is_identifier(local) {
            self.namespaces.push(local.to_string());
        }
    }
}

fn is_identifier(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// Whether a module specifier is a Gemini SDK package or one of its subpaths.
fn is_gemini_specifier(text: &str) -> bool {
    GEMINI_PACKAGES.iter().any(|p| {
        text == *p
            || text
                .strip_prefix(p)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// The bindings every `import .. from`, `require(..)` and `import(..)` of a Gemini package in
/// the file makes.
fn import_bindings(view: &CodeView<'_>) -> Bindings {
    let code = view.code.as_str();
    let mut out = Bindings::default();
    for spec in view.strings.iter().filter(|s| is_gemini_specifier(&s.text)) {
        let before = code[..spec.range.start].trim_end();
        if ends_with_word(before, "from") {
            let from = before.len() - "from".len();
            if let Some(clause) = import_clause(code, from) {
                read_import_clause(clause, &mut out);
            }
        } else if let Some(before_paren) = before.strip_suffix('(') {
            let before_paren = before_paren.trim_end();
            let loader = ["require", "import"]
                .into_iter()
                .find(|kw| ends_with_word(before_paren, kw));
            if let Some(kw) = loader {
                let mut target = before_paren[..before_paren.len() - kw.len()].trim_end();
                if ends_with_word(target, "await") {
                    target = target[..target.len() - "await".len()].trim_end();
                }
                read_binding_target(target, &mut out);
            }
        }
    }
    out
}

/// Whether `text` ends with the whole word `word`.
fn ends_with_word(text: &str, word: &str) -> bool {
    text.ends_with(word) && word_boundary(text, text.len() - word.len(), text.len())
}

/// The clause of the `import` statement whose `from` is at `from`: the code between the
/// nearest `import` keyword before it and the `from`. `None` for a re-export
/// (`export { .. } from`), whose names bind nothing here.
fn import_clause(code: &str, from: usize) -> Option<&str> {
    let head = &code[..from];
    let last = |word: &str| {
        head.match_indices(word)
            .map(|(at, _)| at)
            .filter(|at| word_boundary(head, *at, at + word.len()))
            .last()
    };
    let import = last("import")?;
    if last("export").is_some_and(|export| export > import) {
        return None;
    }
    Some(&head[import + "import".len()..])
}

/// `Default, * as ns`, `{ A, B as C }`, `Default, { A }`: the default and namespace names and
/// the named imports. A type-only import binds nothing a constructor can use.
fn read_import_clause(clause: &str, out: &mut Bindings) {
    let clause = clause.trim();
    if clause.starts_with("type ") || clause.starts_with("type{") {
        return;
    }
    let (head, named) = match (clause.find('{'), clause.rfind('}')) {
        (Some(open), Some(close)) if open < close => (&clause[..open], &clause[open + 1..close]),
        _ => (clause, ""),
    };
    for part in head.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part.strip_prefix('*') {
            Some(star) => {
                if let Some(local) = star.trim().strip_prefix("as") {
                    out.add_namespace(local.trim());
                }
            }
            None => out.add_namespace(part),
        }
    }
    for entry in named.split(',').map(str::trim) {
        if entry.starts_with("type ") {
            continue;
        }
        let mut words = entry.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some(name), None, _) => out.add_named(name, name),
            (Some(name), Some("as"), Some(local)) => out.add_named(name, local),
            _ => {}
        }
    }
}

/// The target of `<target> = require(..)` or `<target> = await import(..)`: a destructuring
/// pattern (`{ A, B: C }`) or a whole-module name.
fn read_binding_target(before: &str, out: &mut Bindings) {
    let Some(target) = before.strip_suffix('=') else {
        return;
    };
    if target.ends_with(['=', '!', '<', '>']) {
        return; // `==`, `!=`, `<=`, `>=`: a comparison, not a binding
    }
    let target = target.trim_end();
    if let Some(pattern) = target.strip_suffix('}') {
        let Some(open) = pattern.rfind('{') else {
            return;
        };
        for entry in pattern[open + 1..].split(',') {
            let entry = entry.split('=').next().unwrap_or_default();
            match entry.split_once(':') {
                Some((name, local)) => out.add_named(name.trim(), local.trim()),
                None => out.add_named(entry.trim(), entry.trim()),
            }
        }
    } else {
        let start = target
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .map_or(0, |i| i + 1);
        out.add_namespace(&target[start..]);
    }
}

// ── Messages ────────────────────────────────────────────────────────────────────────────────

fn defect_message(class: &str, public_key: bool) -> String {
    let mut text = format!(
        "This Gemini SDK client (`{class}`) is built with a key in code that runs in the \
         browser. The Gemini SDKs run in a browser with no opt-in switch, so every visitor can \
         read the key, spend on it and call the model as the app. Move the model call behind \
         the app's own server endpoint, rotate any key that shipped and re-run the inspection."
    );
    if public_key {
        text.push_str(&format!(
            " The key itself is read from a public-prefixed environment variable, which \
             {RULE_PUBLIC_ENV_PREFIX} covers, so it is not repeated here."
        ));
    }
    text
}

fn options_not_shown_message(class: &str) -> String {
    format!(
        "Not assessed: a Gemini SDK client (`{class}`) is built in code that runs in the \
         browser, but its options are not shown in this file, so whether it holds a key that \
         ships to every visitor is not known. If it does, move the model call behind the app's \
         own server endpoint, rotate any key that shipped and re-run the inspection."
    )
}

fn undetermined_message(class: &str, key_shown: bool, reason: &str) -> String {
    let what = if key_shown {
        "is built with a key"
    } else {
        "is built with options that are not shown in this file"
    };
    format!(
        "Not assessed: a Gemini SDK client (`{class}`) {what}, but {reason}, so whether a key \
         ships to every visitor is not known. If this file runs in the browser, move the model \
         call behind the app's own server endpoint, rotate any key that shipped and re-run the \
         inspection."
    )
}

#[cfg(test)]
mod tests;
