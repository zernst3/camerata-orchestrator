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
//!   (`@google/generative-ai`), found three ways: by their class names; by a local name a named
//!   import or a destructuring `require` or `import()` gives them (`{ GoogleGenAI as Gemini }`,
//!   `{ GoogleGenAI: Gemini }`); or through a namespace, default or whole-module binding of
//!   either package (`import * as genai`, `import genai from`, `const genai = require(..)`,
//!   then `new genai.GoogleGenAI(..)`, or `new genai.default.GoogleGenAI(..)` under CommonJS
//!   interop). A `const`, `let` or `var` that takes the class out of such a name binds it too
//!   (`const G = genai.GoogleGenAI`, `const { GoogleGenAI: G } = genai`). The `.then` callback
//!   of an `import()` binds the same way, by its namespace parameter or a destructured one. Code
//!   tokens only ([`CodeView`]): a comment or a string that mentions the client is never read.
//!   In a file that names a Gemini package, `new x.GoogleGenAI(..)` through a receiver bound to
//!   no import may be a Gemini namespace the file does not show, so it is not assessed and the
//!   row says the namespace is not shown.
//! - **The key.** `GoogleGenAI` takes an options object: an `apiKey` option (bare, quoted or
//!   shorthand) in the call or a same-file binding it names, one step, is a key. With no
//!   `apiKey`, an empty call, an object literal without a spread or a same-file binding to one
//!   is settled as no key; anything else (a parameter, a spread, a computed key, an
//!   `x-goog-api-key` header, a call, an import) is options the file does not show. A binding
//!   settles only when it is declared once and never written or shadowed (a parameter of the
//!   same name, `name.x =`, `Object.assign(name, ..)`). Only inline literals count as shown: every
//!   `httpOptions` and `headers` value must be an object literal written at the call or in the
//!   options binding, with no spread. A bound name, a spread, a call, a member, a parameter or
//!   an import there is options the file does not show, so a chain of bound keyless literals is
//!   not assessed too. The value must be the whole literal, with plain `key: value` or shorthand
//!   entries only: a lookup, a member or an operator after it, a getter, a setter, a method or a
//!   `__proto__` key reads a name the file does not show. So does a bound literal that the next
//!   line continues (`[mode]`, `.current`, `|| other`). A keyless literal with an `as` or
//!   `satisfies` cast is not assessed: the cast follows the literal, so it is not read as the
//!   whole value. `GoogleGenerativeAI` takes the key as its first argument, so any argument but
//!   an empty string is a key.
//!
//! # The grades, with exactly the rule's runtime decisions ([`runtime`](super::super::runtime))
//!
//! - Browser code, a key: a Defect at the constructor's first line. When the key reads a
//!   public-prefixed variable the finding points to `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`
//!   instead of repeating it, as the switch's finding does.
//! - Browser code, options or a namespace the file does not show: `NotAssessed` at the
//!   constructor, saying which.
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
use crate::ai_app::patterns::code::{binding_equals, is_ident_char, word_boundary, CodeView};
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
    /// The class is read through a receiver the file binds to no import.
    NamespaceNotShown,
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
        Some(Runtime::Server | Runtime::EdgeFunction | Runtime::Worker) => return Vec::new(),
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
            (Key::NamespaceNotShown, true) => not_assessed(
                view.path,
                client.line,
                namespace_not_shown_message(client.class),
            ),
            (key, false) => not_assessed(
                view.path,
                client.line,
                undetermined_message(client.class, key, reason),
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
    let foreign = foreign_names(view);
    let names_a_package = view.strings.iter().any(|s| is_gemini_specifier(&s.text));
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
        let unbound = bindings.class_of(path).is_none();
        let class = match bindings.class_of(path) {
            Some(class) => class,
            None if names_a_package => match unbound_receiver_class(path, &bindings, &foreign) {
                Some(class) => class,
                None => continue,
            },
            None => continue,
        };
        let after = rest[path_len..].trim_start();
        if !after.starts_with('(') {
            continue;
        }
        let open = code.len() - after.len();
        let close = view.closing_paren(open).unwrap_or(code.len() - 1);
        let args = open..close + 1;
        let key = if unbound {
            Key::NamespaceNotShown
        } else if class == GENAI_CLIENT {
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

/// The client class of `receiver.Class` when the file binds the receiver to no import at all: it
/// may be a Gemini namespace the file does not show, so it fails closed. A receiver bound to a
/// Gemini import is read as a namespace, and one bound to another package's import is decidable.
fn unbound_receiver_class(
    path: &str,
    bindings: &Bindings,
    foreign: &BTreeSet<String>,
) -> Option<&'static str> {
    let (receiver, member) = path.split_once('.')?;
    let member = without_default(member);
    let class = CLIENTS.iter().copied().find(|c| *c == member)?;
    let bound = bindings.namespaces.iter().any(|n| n == receiver) || foreign.contains(receiver);
    (!bound && is_identifier(receiver)).then_some(class)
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
    let plain_object = |r: Range<usize>| is_plain_object(view, r);
    let text = code[first.clone()].trim();
    let single_identifier = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$');
    // The scopes the `apiKey` search reads, and the options binding's own, each one step deep: a
    // computed key or an `x-goog-api-key` header in any of them may carry the key.
    let mut scopes = with_bindings(view, args);
    if single_identifier {
        if let Some(init) = view.initializer_of(text) {
            scopes.extend(with_bindings(view, init));
        }
    }
    // An `httpOptions` or `headers` value is shown only when it is one whole inline object
    // literal of plain entries (see `is_plain_object`). A bound name, a call, a member, a lookup,
    // a parameter or an import is not read, so the options are not shown; that covers a write
    // after a binding and a shadowing parameter without tracking either. It reads every scope
    // above, so it errs toward not assessed.
    let shown_object = |value: Range<usize>| is_plain_object(view, value);
    let may_hold_key = scopes.iter().any(|scope| {
        has_computed_key(code[scope.clone()].trim())
            || view
                .strings_in(scope.clone())
                .any(|s| s.text.eq_ignore_ascii_case("x-goog-api-key"))
            || option_values(view, scope.clone(), &["httpOptions", "headers"])
                .into_iter()
                .any(|value| !shown_object(value))
    });
    let settled = !may_hold_key
        && if single_identifier {
            binding_is_settled(view, text)
                && view
                    .initializer_of(text)
                    .is_some_and(|init| !continues_past(view, init.end) && plain_object(init))
        } else {
            plain_object(first)
        };
    if settled {
        Key::Absent
    } else {
        Key::NotShown
    }
}

/// Whether the statement goes on past `end`, where the line cut it: the next code is a lookup, a
/// member, a call or an operator, which JavaScript joins to the line before. `++` and `--` start
/// a statement of their own.
fn continues_past(view: &CodeView<'_>, end: usize) -> bool {
    let rest = view.code[end..].trim_start();
    !rest.starts_with("++")
        && !rest.starts_with("--")
        && rest.starts_with([
            '[', '(', '.', '?', '|', '&', '+', '-', '*', '/', '%', '^', '=', '<', '>',
        ])
}

/// Whether a range is one whole object literal of plain entries: the brace that closes its first
/// `{` is its last code character (so no lookup, member or operator follows it), and every entry
/// is `key: value` or a shorthand name, with no spread, computed key, getter, setter, method or
/// `__proto__` (which would read a name the file does not show).
fn is_plain_object(view: &CodeView<'_>, range: Range<usize>) -> bool {
    let code = view.code.as_str();
    let text = code[range.clone()].trim().trim_end_matches(';').trim_end();
    if !text.starts_with('{') || !text.ends_with('}') || text.contains("...") {
        return false;
    }
    if view
        .strings_in(range)
        .any(|s| s.text.eq_ignore_ascii_case("__proto__"))
    {
        return false;
    }
    let inner = &text[1..text.len() - 1];
    let (mut depth, mut entry_start) = (0usize, 0usize);
    let mut entries = Vec::new();
    for (at, c) in inner.char_indices() {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return false, // the literal closed before its last character
            },
            ',' if depth == 0 => {
                entries.push(&inner[entry_start..at]);
                entry_start = at + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return false;
    }
    entries.push(&inner[entry_start..]);
    entries.iter().map(|e| e.trim()).all(|entry| {
        if entry.is_empty() {
            return true; // a trailing comma, or a quoted key masked to blanks before its colon
        }
        let key = match entry.split_once(':') {
            // The key is what precedes the first colon: one name (or blanks, for a quoted key).
            Some((key, _)) => key.trim(),
            None => entry,
        };
        key != "__proto__"
            && (key.is_empty()
                || key
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$')))
    })
}

/// Whether an object literal's code has a computed key (`{ [name]: v }`), which may be `apiKey`.
fn has_computed_key(text: &str) -> bool {
    let mut previous = ' ';
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if c == '[' && matches!(previous, '{' | ',') {
            return true;
        }
        previous = c;
    }
    false
}

/// Whether a same-file options name is one binding that nothing else touches: declared once with
/// `const`, `let` or `var`, and every other use is the only argument of a `new` call. A second
/// binding of the name (a parameter, a destructuring) or any write after it (`name.x =`,
/// `name[..] =`, `name =`, `Object.assign(name, ..)`) is another use, so it is not settled: the
/// object the constructor gets may not be the one declared.
fn binding_is_settled(view: &CodeView<'_>, name: &str) -> bool {
    let code = view.code.as_str();
    let mut declared = 0;
    for at in view.word_offsets(name) {
        let before = code[..at].trim_end();
        let after = code[at + name.len()..].trim_start();
        if ["const", "let", "var"]
            .iter()
            .any(|kw| ends_with_word(before, kw))
        {
            declared += 1;
            continue;
        }
        let sole_argument = before.strip_suffix('(').is_some_and(|callee| {
            let callee = callee.trim_end();
            let path_at = callee
                .char_indices()
                .rev()
                .find(|(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.')))
                .map_or(0, |(i, c)| i + c.len_utf8());
            path_at < callee.len() && ends_with_word(callee[..path_at].trim_end(), "new")
        }) && (after.is_empty() || after.starts_with(')'));
        if !sole_argument {
            return false;
        }
    }
    declared == 1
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
                let member = without_default(member);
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

/// The byte offset where the name that ends `text` starts: after the last character that is not
/// part of a name, whatever its width (a no-break space is two bytes).
fn name_start(text: &str) -> usize {
    text.char_indices()
        .rev()
        .find(|(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | '$')))
        .map_or(0, |(i, c)| i + c.len_utf8())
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
                if kw == "import" && read_then_callback(&code[spec.range.end..], &mut out) {
                    continue;
                }
                let mut target = before_paren[..before_paren.len() - kw.len()].trim_end();
                if ends_with_word(target, "await") {
                    target = target[..target.len() - "await".len()].trim_end();
                }
                read_binding_target(target, &mut out);
            }
        }
    }
    read_member_aliases(view, &mut out);
    out
}

/// The member a `receiver.member` path reads once a CommonJS `default` between them is passed.
fn without_default(member: &str) -> &str {
    member.strip_prefix("default.").unwrap_or(member)
}

/// The names a `const`, `let` or `var` takes out of a bound module name: the class as a member or
/// through a destructuring.
fn read_member_aliases(view: &CodeView<'_>, out: &mut Bindings) {
    let code = view.code.as_str();
    let declarations = ["const", "let", "var"].into_iter().flat_map(|kw| {
        view.word_offsets(kw)
            .into_iter()
            .map(move |at| at + kw.len())
    });
    for at in declarations {
        let rest = code[at..].trim_start();
        let start = code.len() - rest.len();
        if let Some(pattern) = rest.strip_prefix('{') {
            let Some(close) = pattern.find('}') else {
                continue;
            };
            let module = bound_name(code, start + close + 2);
            let module = module.map(|m| m.strip_suffix(".default").unwrap_or(m));
            if module.is_some_and(|m| out.namespaces.iter().any(|n| n == m)) {
                read_pattern_entries(&pattern[..close], out);
            }
        } else {
            let len = rest.find(|c| !is_ident_char(c)).unwrap_or(rest.len());
            let member = bound_name(code, start + len).filter(|path| path.contains('.'));
            if let Some(class) = member.and_then(|path| out.class_of(path)) {
                out.classes.push((rest[..len].to_string(), class));
            }
        }
    }
}

/// The dotted name a binding takes, when its value is that name alone (no call, lookup or
/// optional chain follows it). `from` is where the bound name or pattern ends.
fn bound_name(code: &str, from: usize) -> Option<&str> {
    let value = code[binding_equals(code.as_bytes(), from)? + 1..].trim_start();
    let len = value
        .find(|c: char| !(is_ident_char(c) || c == '.'))
        .unwrap_or(value.len());
    let after = value[len..].trim_start();
    (len > 0 && !after.starts_with(['(', '[', '?'])).then_some(&value[..len])
}

/// The names that every import of any other package binds, so a receiver among them is known
/// not to be a Gemini namespace.
fn foreign_names(view: &CodeView<'_>) -> BTreeSet<String> {
    let code = view.code.as_str();
    let words = |text: &str, out: &mut BTreeSet<String>| {
        for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')) {
            if is_identifier(word) {
                out.insert(word.to_string());
            }
        }
    };
    let mut out = BTreeSet::new();
    for spec in view
        .strings
        .iter()
        .filter(|s| !is_gemini_specifier(&s.text))
    {
        let before = code[..spec.range.start].trim_end();
        if ends_with_word(before, "from") {
            if let Some(clause) = import_clause(code, before.len() - "from".len()) {
                words(clause, &mut out);
            }
        } else if let Some(before_paren) = before.strip_suffix('(') {
            let before_paren = before_paren.trim_end();
            let Some(kw) = ["require", "import"]
                .into_iter()
                .find(|kw| ends_with_word(before_paren, kw))
            else {
                continue;
            };
            let mut target = before_paren[..before_paren.len() - kw.len()].trim_end();
            if ends_with_word(target, "await") {
                target = target[..target.len() - "await".len()].trim_end();
            }
            let Some(target) = target.strip_suffix('=') else {
                continue;
            };
            let target = target.trim_end();
            if target.ends_with('}') {
                if let Some(open) = target.rfind('{') {
                    words(&target[open..], &mut out);
                }
            } else {
                words(&target[name_start(target)..], &mut out);
            }
        }
    }
    out
}

/// The callback of `import("..").then(..)`, given the code after the specifier: its first
/// parameter is the module (a namespace name) or a destructuring of it. `true` when a `.then`
/// follows, so the statement's own target holds the promise and not the module.
fn read_then_callback(after: &str, out: &mut Bindings) -> bool {
    let Some(rest) = after.trim_start().strip_prefix(')') else {
        return false;
    };
    let Some(rest) = rest.trim_start().strip_prefix(".then") else {
        return false;
    };
    let Some(mut rest) = rest.trim_start().strip_prefix('(').map(str::trim_start) else {
        return true;
    };
    if let Some(r) = strip_word(rest, "async") {
        rest = r;
    }
    if let Some(r) = strip_word(rest, "function") {
        rest = r.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '$');
        rest = rest.trim_start();
    }
    let params = rest.strip_prefix('(').unwrap_or(rest).trim_start();
    if let Some(pattern) = params.strip_prefix('{') {
        if let Some(close) = pattern.find('}') {
            read_pattern_entries(&pattern[..close], out);
        }
    } else {
        let end = params
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .unwrap_or(params.len());
        out.add_namespace(&params[..end]);
    }
    true
}

/// `text` without a leading whole word `word`, and the space after it.
fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    text.strip_prefix(word)
        .filter(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$'))
        .map(str::trim_start)
}

/// The entries of a destructuring pattern (`A, B: C, D = 1`).
fn read_pattern_entries(inner: &str, out: &mut Bindings) {
    for entry in inner.split(',') {
        let entry = entry.split('=').next().unwrap_or_default();
        match entry.split_once(':') {
            Some((name, local)) => out.add_named(name.trim(), local.trim()),
            None => out.add_named(entry.trim(), entry.trim()),
        }
    }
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
        read_pattern_entries(&pattern[open + 1..], out);
    } else {
        out.add_namespace(&target[name_start(target)..]);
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

/// Said of a client whose class comes through a receiver the file binds to no import.
const NAMESPACE_NOT_SHOWN: &str = "The namespace this client comes from is not shown in this file.";

fn namespace_not_shown_message(class: &str) -> String {
    format!(
        "Not assessed: a Gemini SDK client (`{class}`) is built in code that runs in the \
         browser. {NAMESPACE_NOT_SHOWN} Whether it holds a key that ships to every visitor is \
         not known. If it does, move the model call behind the app's own server endpoint, rotate \
         any key that shipped and re-run the inspection."
    )
}

fn undetermined_message(class: &str, key: &Key, reason: &str) -> String {
    let what = match key {
        Key::Shown(_) => format!("is built with a key, but {reason}"),
        Key::NamespaceNotShown => format!("is built here. {NAMESPACE_NOT_SHOWN} Also {reason}"),
        _ => format!("is built with options that are not shown in this file, but {reason}"),
    };
    format!(
        "Not assessed: a Gemini SDK client (`{class}`) {what}, so whether a key ships to every \
         visitor is not known. If this file runs in the browser, move the model call behind the \
         app's own server endpoint, rotate any key that shipped and re-run the inspection."
    )
}

#[cfg(test)]
mod tests;
