//! Cloud Functions: finding the functions packages and recognising their HTTP and callable
//! handlers (design section 8).
//!
//! Cloud Functions for Firebase written in TypeScript or JavaScript need no new grammar: the
//! existing tree-sitter extractors read them. This module finds the packages, finds the
//! `onRequest` / `onCall` handlers in them, and offers the small textual checks the rules ask of
//! a handler's body (design 7.10). The body checks are textual on purpose: they look for the
//! presence of a call or a reference, never for what a value flows to, and every one is read in
//! the false-negative direction (a token this module does not recognise means "no finding").

use std::collections::HashMap;

use tree_sitter::Node;

use crate::extract::ecma::{self, EcmaDialect};
use crate::extract::paths::is_test_path;
use crate::extract::{imports, lang_for_path, SourceLang};

/// HTTP request handler or callable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HandlerKind {
    Request,
    Call,
}

/// One `onRequest` / `onCall` handler.
#[derive(Debug, Clone)]
pub(crate) struct Handler {
    pub kind: HandlerKind,
    /// The exported binding (`createOrder`), or `<anonymous>`.
    pub name: String,
    pub file: String,
    /// 1-based line of the `onRequest` / `onCall` call.
    pub line: usize,
    /// The handler's source (a function expression, a resolved same-file function, or the whole
    /// wrapper call) plus the source of same-file helpers it calls, one level.
    pub body: String,
    /// The formal parameters of the handler function.
    pub params: String,
    /// The options object literal, when the first argument is one.
    pub options: Option<String>,
    /// The callee of the call wrapping the handler (`withAuth`), when it is wrapped.
    pub wrapper: Option<String>,
    /// `onRequest(app)` with `app` bound to an Express or Hono application.
    pub express_app: bool,
}

/// A directory holding a `package.json` that depends on `firebase-functions`.
#[derive(Debug, Clone)]
pub(crate) struct FunctionsPackage {
    pub dir: String,
    /// `(path, content)` of the JS/TS files that belong to it.
    pub files: Vec<(String, String)>,
    pub handlers: Vec<Handler>,
}

/// What discovery found.
#[derive(Debug, Clone, Default)]
pub(crate) struct Discovery {
    pub packages: Vec<FunctionsPackage>,
    /// Directories of Cloud Functions written in Python (not inspected in this version, G13).
    pub python_dirs: Vec<String>,
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

fn in_node_modules(path: &str) -> bool {
    path.split('/').any(|s| s == "node_modules")
}

/// Whether `package.json` text lists `name` in any dependency block.
pub(crate) fn manifest_depends_on(manifest: &str, name: &str) -> bool {
    manifest_dependencies(manifest).iter().any(|d| d == name)
}

/// Every dependency name in `package.json` text (all blocks). Empty when it does not parse.
pub(crate) fn manifest_dependencies(manifest: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(manifest) else {
        return Vec::new();
    };
    [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ]
    .iter()
    .filter_map(|block| value.get(block).and_then(|b| b.as_object()))
    .flat_map(|o| o.keys().cloned())
    .collect()
}

fn is_source_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !lower.ends_with(".d.ts")
        && ["ts", "tsx", "js", "mjs", "cjs", "mts", "cts"]
            .iter()
            .any(|e| lower.ends_with(&format!(".{e}")))
}

/// Find the functions packages in `files` and the handlers in them.
pub(crate) fn discover(files: &[(String, String)]) -> Discovery {
    let mut dirs: Vec<String> = Vec::new();
    let mut python_dirs: Vec<String> = Vec::new();
    for (path, content) in files {
        if in_node_modules(path) {
            continue;
        }
        match basename(path) {
            "package.json" if manifest_depends_on(content, "firebase-functions") => {
                dirs.push(dir_of(path).to_string());
            }
            "requirements.txt" | "pyproject.toml" if content.contains("firebase-functions") => {
                python_dirs.push(dir_of(path).to_string());
            }
            _ => {}
        }
    }
    dirs.sort();
    dirs.dedup();
    python_dirs.sort();
    python_dirs.dedup();
    let mut packages: Vec<FunctionsPackage> = dirs
        .iter()
        .map(|dir| FunctionsPackage {
            dir: dir.clone(),
            files: Vec::new(),
            handlers: Vec::new(),
        })
        .collect();
    for (path, content) in files {
        if in_node_modules(path) || !is_source_file(path) || is_test_path(path) {
            continue;
        }
        // The nearest enclosing functions package.
        let Some(package) = packages
            .iter_mut()
            .filter(|p| p.dir.is_empty() || path.starts_with(&format!("{}/", p.dir)))
            .max_by_key(|p| p.dir.len())
        else {
            continue;
        };
        let relative = if package.dir.is_empty() {
            path.as_str()
        } else {
            &path[package.dir.len() + 1..]
        };
        // Compiled output is not source.
        if matches!(relative.split('/').next(), Some("lib" | "dist")) {
            continue;
        }
        package.files.push((path.clone(), content.clone()));
    }
    for package in &mut packages {
        let mut handlers = Vec::new();
        for (path, content) in &package.files {
            handlers.extend(handlers_in_file(path, content));
        }
        package.handlers = handlers;
    }
    Discovery {
        packages,
        python_dirs,
    }
}

fn dialect_for(path: &str) -> Option<EcmaDialect> {
    match lang_for_path(path)? {
        SourceLang::TypeScript => Some(EcmaDialect::TypeScript),
        SourceLang::Tsx => Some(EcmaDialect::Tsx),
        SourceLang::JavaScript => Some(EcmaDialect::JavaScript),
        SourceLang::Rust | SourceLang::Python => None,
    }
}

fn text<'s>(node: Node<'_>, source: &'s str) -> &'s str {
    source.get(node.byte_range()).unwrap_or_default()
}

/// Whether the file reads from the Firebase Functions SDK at all.
fn uses_functions_sdk(path: &str, source: &str) -> bool {
    let Some(lang) = lang_for_path(path) else {
        return false;
    };
    imports(lang, source)
        .iter()
        .any(|i| i.specifier.starts_with("firebase-functions"))
        || source.contains("require('firebase-functions")
        || source.contains("require(\"firebase-functions")
}

/// Every handler in one file.
pub(crate) fn handlers_in_file(path: &str, source: &str) -> Vec<Handler> {
    let Some(dialect) = dialect_for(path) else {
        return Vec::new();
    };
    if !uses_functions_sdk(path, source) {
        return Vec::new();
    }
    let Some(tree) = ecma::parse(dialect, source) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let decls = declarations(root, source);
    let mut out = Vec::new();
    // An explicit stack: a hostile file cannot overflow the call stack.
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "call_expression" {
            if let Some(h) = handler_at(node, path, source, &decls) {
                out.push(h);
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    out.sort_by_key(|h| h.line);
    out
}

/// Top-level named functions and variable initialisers, by name.
fn declarations<'t>(root: Node<'t>, source: &str) -> HashMap<String, Node<'t>> {
    let mut map = HashMap::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_declaration" => {
                if let Some(name) = node.child_by_field_name("name") {
                    map.insert(text(name, source).to_string(), node);
                }
            }
            "variable_declarator" => {
                if let (Some(name), Some(value)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("value"),
                ) {
                    map.insert(text(name, source).to_string(), value);
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    map
}

fn is_function_node(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "arrow_function" | "function_expression" | "function" | "function_declaration"
    )
}

fn handler_kind(callee: Node<'_>, source: &str) -> Option<HandlerKind> {
    let kind_of = |name: &str| match name {
        "onRequest" => Some(HandlerKind::Request),
        "onCall" => Some(HandlerKind::Call),
        _ => None,
    };
    match callee.kind() {
        // `onRequest(...)` / `onCall(...)` imported by name.
        "identifier" => kind_of(text(callee, source)),
        // `https.onRequest(...)`, `functions.https.onCall(...)`,
        // `functions.region('x').https.onRequest(...)`.
        "member_expression" => {
            let property = callee.child_by_field_name("property")?;
            let object = callee.child_by_field_name("object")?;
            let through_https = match object.kind() {
                "identifier" => text(object, source) == "https",
                "member_expression" => object
                    .child_by_field_name("property")
                    .is_some_and(|p| text(p, source) == "https"),
                _ => false,
            };
            if through_https {
                kind_of(text(property, source))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn handler_at(
    call: Node<'_>,
    path: &str,
    source: &str,
    decls: &HashMap<String, Node<'_>>,
) -> Option<Handler> {
    let callee = call.child_by_field_name("function")?;
    let kind = handler_kind(callee, source)?;
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let args: Vec<Node<'_>> = arguments.named_children(&mut cursor).collect();
    let handler_arg = *args.last()?;
    let options =
        (args.len() >= 2 && args[0].kind() == "object").then(|| text(args[0], source).to_string());

    let mut express_app = false;
    let mut wrapper = None;
    let function_node: Option<Node<'_>> = match handler_arg.kind() {
        k if is_function_node(handler_arg) && k != "function_declaration" => Some(handler_arg),
        "identifier" => {
            let name = text(handler_arg, source);
            match decls.get(name).copied() {
                Some(n) if is_function_node(n) => Some(n),
                Some(n) if is_framework_app(n, source) => {
                    express_app = true;
                    None
                }
                _ => return None,
            }
        }
        "call_expression" => {
            wrapper = handler_arg
                .child_by_field_name("function")
                .map(|c| text(c, source).to_string());
            first_function(handler_arg)
        }
        _ => return None,
    };
    let (body, params) = match (function_node, express_app) {
        (Some(f), _) => (
            text(f, source).to_string(),
            f.child_by_field_name("parameters")
                .or_else(|| f.child_by_field_name("parameter"))
                .map(|p| text(p, source).to_string())
                .unwrap_or_default(),
        ),
        (None, true) => (String::new(), String::new()),
        (None, false) => (text(handler_arg, source).to_string(), String::new()),
    };
    let body = with_helpers(&body, decls, source);
    Some(Handler {
        kind,
        name: exported_name(call, source),
        file: path.to_string(),
        line: call.start_position().row + 1,
        body,
        params,
        options,
        wrapper,
        express_app,
    })
}

/// `express()` or `new Hono()`: an application whose routes carry the verification, if any.
fn is_framework_app(node: Node<'_>, source: &str) -> bool {
    match node.kind() {
        "call_expression" => node
            .child_by_field_name("function")
            .is_some_and(|f| text(f, source) == "express"),
        "new_expression" => node
            .child_by_field_name("constructor")
            .is_some_and(|c| matches!(text(c, source), "Hono" | "express")),
        _ => false,
    }
}

/// The first function expression among the descendants of `node`.
fn first_function(node: Node<'_>) -> Option<Node<'_>> {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if is_function_node(n) && n.kind() != "function_declaration" {
            return Some(n);
        }
        let mut cursor = n.walk();
        let mut children: Vec<Node<'_>> = n.children(&mut cursor).collect();
        children.reverse();
        stack.extend(children);
    }
    None
}

/// The exported binding a handler call is assigned to.
fn exported_name(call: Node<'_>, source: &str) -> String {
    let mut current = call.parent();
    let mut depth = 0;
    while let Some(node) = current {
        depth += 1;
        if depth > 8 {
            break;
        }
        match node.kind() {
            "variable_declarator" => {
                if let Some(name) = node.child_by_field_name("name") {
                    return text(name, source).to_string();
                }
            }
            "assignment_expression" => {
                if let Some(left) = node.child_by_field_name("left") {
                    let l = text(left, source);
                    for prefix in ["module.exports.", "exports."] {
                        if let Some(rest) = l.strip_prefix(prefix) {
                            return rest.to_string();
                        }
                    }
                }
            }
            "pair" => {
                if let Some(key) = node.child_by_field_name("key") {
                    return text(key, source).trim_matches(['"', '\'']).to_string();
                }
            }
            "program" => break,
            _ => {}
        }
        current = node.parent();
    }
    "<anonymous>".to_string()
}

/// `body` plus the source of the same-file functions it calls, one level.
fn with_helpers(body: &str, decls: &HashMap<String, Node<'_>>, source: &str) -> String {
    let mut out = body.to_string();
    let mut seen: Vec<&str> = Vec::new();
    for (name, node) in decls {
        if !is_function_node(*node) || seen.contains(&name.as_str()) {
            continue;
        }
        if body.contains(&format!("{name}(")) {
            seen.push(name);
            out.push('\n');
            out.push_str(text(*node, source));
        }
    }
    out
}

// ── textual checks on a handler's body ──────────────────────────────────────────────────────

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// `needle` occurs in `hay` not glued to a preceding identifier character.
fn contains_token(hay: &str, needle: &str) -> bool {
    hay.match_indices(needle).any(|(i, _)| {
        hay[..i]
            .chars()
            .last()
            .is_none_or(|c| !is_ident_char(c) && c != '.')
    })
}

/// Server-side verification of the user behind a request: an ID token, a session cookie, or a
/// `verifyToken(` that is not App Check's (another identity provider's check of its own token).
pub(crate) fn verifies_caller(text: &str) -> bool {
    ["verifyIdToken(", "verifySessionCookie("]
        .iter()
        .any(|t| text.contains(t))
        || verify_token_calls(text).any(|app_check| !app_check)
}

/// Server-side verification of an App Check token. It shows that the request comes from the app
/// and does not say which user sent it, so it never counts as [`verifies_caller`].
pub(crate) fn verifies_app_check(text: &str) -> bool {
    verify_token_calls(text).any(|app_check| app_check)
}

/// Every `verifyToken(` call in `text`: true when its receiver is App Check
/// (`getAppCheck().verifyToken(`, `admin.appCheck().verifyToken(`, `appCheck.verifyToken(`,
/// the same split over two lines, or reached through a variable assigned from `getAppCheck()`
/// or `appCheck()`).
fn verify_token_calls(text: &str) -> impl Iterator<Item = bool> + '_ {
    text.match_indices("verifyToken(")
        .map(move |(at, _)| receiver_is_app_check(text, at))
}

/// Whether the `verifyToken(` at `at` reads an App Check token. Walks the receiver back to the
/// statement boundary, skipping white space so a `getAppCheck()` split over two lines still
/// counts, and resolves a plain `name.verifyToken(` when `name` is assigned from `getAppCheck()`
/// or `appCheck()` in the same text.
fn receiver_is_app_check(text: &str, at: usize) -> bool {
    let mut receiver: Vec<char> = text[..at]
        .chars()
        .rev()
        .take(400)
        .take_while(|c| {
            is_ident_char(*c) || c.is_whitespace() || matches!(c, '.' | '(' | ')' | '?')
        })
        .collect();
    receiver.reverse();
    let receiver: String = receiver.into_iter().collect();
    if receiver.to_ascii_lowercase().contains("appcheck") {
        return true;
    }
    // A plain `name.verifyToken(`: resolve `name` to its assignment.
    let Some(before_dot) = receiver.trim_end().strip_suffix('.') else {
        return false;
    };
    let name: String = before_dot
        .chars()
        .rev()
        .take_while(|c| is_ident_char(*c))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    !name.is_empty() && assigned_from_app_check(text, &name)
}

/// Whether `name` is assigned from `getAppCheck()` or `appCheck()` (as a whole word) anywhere in
/// `text`: `const name = getAppCheck()`, `name = admin.appCheck()`, with an optional `await`.
fn assigned_from_app_check(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        if text[..at].chars().last().is_some_and(is_ident_char) {
            return false;
        }
        let after = &text[at + name.len()..];
        if after.chars().next().is_some_and(is_ident_char) {
            return false;
        }
        let Some(rest) = after.trim_start().strip_prefix('=') else {
            return false;
        };
        if rest.starts_with(['=', '>']) {
            return false; // `==`, `===` or `=>`, not an assignment
        }
        let rest = rest.trim_start();
        let rest = rest.strip_prefix("await").map_or(rest, str::trim_start);
        let Some(paren) = rest.find('(') else {
            return false;
        };
        let factory: String = rest[..paren]
            .chars()
            .rev()
            .take_while(|c| is_ident_char(*c))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        factory == "getAppCheck" || factory == "appCheck"
    })
}

/// What the `authPolicy` option of a callable asks before the handler runs. Firebase has deprecated
/// the option and still runs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthPolicy {
    /// No such option, or a callback whose whole body is `true`: everyone gets in.
    Open,
    /// `isSignedIn()` or a callback that only asks whether `auth` is there: any signed in user
    /// gets in, so it does not decide whose record the handler may touch.
    SignedIn,
    /// A claim, a comparison with the input, or a callback defined elsewhere.
    Decides,
    /// An in-place callback whose body this reader's grammar cannot reduce to the above. Held for a
    /// person, never silent and never called open.
    Held,
}

/// Read the `authPolicy` option out of the text of a callable's options object.
pub(crate) fn auth_policy(options: Option<&str>) -> AuthPolicy {
    let options = options.unwrap_or_default();
    for (at, name) in options.match_indices("authPolicy") {
        let whole_word = options[..at]
            .chars()
            .last()
            .is_none_or(|c| !is_ident_char(c));
        let rest = options[at + name.len()..].trim_start();
        if !whole_word || rest.starts_with(is_ident_char) {
            continue;
        }
        if let Some(value) = rest.strip_prefix(':') {
            return policy_of(option_value(value));
        }
        // A method written in place (`authPolicy(auth) { ... }`): read it like any other
        // in-place callback.
        if rest.starts_with('(') {
            return match callback_parts(rest) {
                Some((params, body)) => classify_callback(&params, &body),
                None => AuthPolicy::Held,
            };
        }
        // Object shorthand (`{ authPolicy }`): the function is defined where this does not look.
        if rest.starts_with([',', '}']) {
            return AuthPolicy::Decides;
        }
    }
    AuthPolicy::Open
}

/// The text of one option's value: up to the comma or bracket that ends it.
fn option_value(text: &str) -> &str {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return &text[..i],
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return &text[..i],
            _ => {}
        }
    }
    text
}

// The grammar of an `authPolicy` this reader understands. Anything outside it is held for a
// person (`AuthPolicy::Held`), never silent and never called open.
//
// * Shape: `isSignedIn(...)`; an arrow (`params => body`); a `function` expression; or a method
//   written in place (`(params) { body }`). A bare name or a call like `hasClaim("admin")` is a
//   policy defined elsewhere, which this does not read, so `Decides`.
// * Parameters: the first is the authenticated principal, the second is the request input. Each is
//   a plain identifier (an `_` prefix is kept) or a `{ }` / `[ ]` destructuring pattern. A
//   TypeScript type (`: T`), an optional marker (`?`) and a default (`= v`) outside the pattern
//   are stripped; a type behind the parameter list (an arrow's return type) is dropped too.
// * Body: references to those parameters and their members (`auth`, `auth.uid`, `auth?.token`,
//   destructured names), the operators `!`, `!!`, `&&`, `||`, comparisons, template literals and
//   calls, or a constant (`true`, `false`, `Promise.resolve(true | false)`).
// * Verdict:
//   - `Decides` (safe, silent): reads a claim (`.token`), compares with the input (the second
//     parameter), compares the principal or its `uid` with a value that is not `null` / `undefined`
//     / empty, puts the principal in a template literal, or passes it to a call other than
//     `Boolean`, `console.*` or `logger.*`.
//   - `SignedIn` (held, "any signed in user"): looks at the principal only to check it is there.
//   - `Open` (reported, "unauthenticated"): never looks at the principal and the body always
//     allows (a `true` constant).
//   - `Held`: an in-place callback this grammar cannot place (an unparsable body, or a body that
//     references neither parameter and is not a recognised constant).

/// Classify an `authPolicy` value against the grammar documented above.
fn policy_of(value: &str) -> AuthPolicy {
    let value = value.trim();
    if value
        .trim_start_matches("async")
        .trim_start()
        .starts_with("isSignedIn(")
    {
        return AuthPolicy::SignedIn;
    }
    match callback_parts(value) {
        Some((params, body)) => classify_callback(&params, &body),
        // Looks like an in-place callback but could not be read: held, not silently `Decides`.
        None if looks_like_callback(value) => AuthPolicy::Held,
        // A bare name or call: a policy defined elsewhere, which this does not read.
        None => AuthPolicy::Decides,
    }
}

/// Whether `value` is an attempt at an in-place callback (arrow, `function` expression or method),
/// as opposed to a bare name or a call to a policy defined elsewhere.
fn looks_like_callback(value: &str) -> bool {
    let value = value
        .trim()
        .strip_prefix("async")
        .map_or(value.trim(), str::trim_start);
    value.starts_with("function") || value.starts_with('(') || split_arrow(value).is_some()
}

/// Split an in-place callback into its parameter list and body text. Handles an arrow
/// (`(a, b) => body`), a `function` expression (`function (a) { body }`) and a method written in
/// place (`(a) { body }`). Returns `None` for anything that is not an in-place callback, such as a
/// bare name or a call like `hasClaim("admin")`.
fn callback_parts(value: &str) -> Option<(String, String)> {
    let value = value
        .trim()
        .strip_prefix("async")
        .map_or(value.trim(), str::trim_start);
    // `function [name] (params) { body }`
    if let Some(rest) = value.strip_prefix("function") {
        let rest = rest.trim_start();
        // optional function name before the parameter list
        let rest = &rest[rest
            .find('(')
            .filter(|&i| rest[..i].chars().all(is_ident_char))?..];
        let (params, after) = balanced(rest, '(', ')')?;
        let (body, _) = balanced(skip_return_type(after), '{', '}')?;
        return Some((params, body));
    }
    // Arrow: `params => body` (params may or may not be parenthesised).
    if let Some((params, body)) = split_arrow(value) {
        return Some((params, body));
    }
    // Method written in place: `(params) { body }`.
    if value.starts_with('(') {
        let (params, after) = balanced(value, '(', ')')?;
        let (body, _) = balanced(skip_return_type(after), '{', '}')?;
        return Some((params, body));
    }
    None
}

/// Skip a return type annotation (`): Promise<boolean> { ... }`) between the parameter list and the
/// body brace, so the body brace can be read. Returns the text from the body brace on, or the input
/// unchanged when there is no annotation. A type that is itself an object (`: { ok: boolean }`) is
/// left for the body reader, which then holds the callback for a person.
fn skip_return_type(after: &str) -> &str {
    let after = after.trim_start();
    let Some(rest) = after.strip_prefix(':') else {
        return after;
    };
    let bytes = rest.as_bytes();
    let mut depth = 0i32;
    for (i, c) in rest.char_indices() {
        match c {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' => depth -= 1,
            '>' if depth > 0 && i > 0 && bytes[i - 1] != b'=' => depth -= 1,
            '{' if depth == 0 => return &rest[i..],
            _ => {}
        }
    }
    rest
}

/// Split an arrow into its parameter list and body. When the value starts with `(` the parameters
/// are taken with [`balanced`], so a return type between the `)` and the `=>` falls off; otherwise
/// a bare single parameter (`auth => body`) is taken up to the top-level `=>`. `None` when there is
/// no arrow outside brackets.
fn split_arrow(value: &str) -> Option<(String, String)> {
    let value = value.trim();
    if value.starts_with('(') {
        let (params, after) = balanced(value, '(', ')')?;
        let after = after.trim_start();
        let body = match after.strip_prefix("=>") {
            Some(body) => body,
            // An arrow's return type annotation (`(a): T => body`) sits before the `=>`.
            None => {
                let type_and_body = after.strip_prefix(':')?;
                let arrow = top_level_arrow(type_and_body)?;
                &type_and_body[arrow + 2..]
            }
        };
        return Some((params, body.trim().to_string()));
    }
    let arrow = top_level_arrow(value)?;
    Some((
        value[..arrow].trim().to_string(),
        value[arrow + 2..].trim().to_string(),
    ))
}

/// The byte index of the first `=>` that sits outside brackets, or `None`.
fn top_level_arrow(value: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    while i + 1 < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'=' if bytes[i + 1] == b'>' && depth == 0 => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// The substring between the first `open` and its matching `close`, and the text after the
/// `close`. `open` must be the first non-space character.
fn balanced(text: &str, open: char, close: char) -> Option<(String, &str)> {
    let text = text.trim_start();
    let mut chars = text.char_indices();
    let (start, first) = chars.next()?;
    if first != open {
        return None;
    }
    let mut depth = 1i32;
    for (i, c) in chars {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some((
                    text[start + open.len_utf8()..i].to_string(),
                    &text[i + close.len_utf8()..],
                ));
            }
        }
    }
    None
}

/// Classify an in-place callback by what its body does with the parameters, per the grammar above.
fn classify_callback(params: &str, body: &str) -> AuthPolicy {
    let (first, second) = first_two_params(params);
    // Reads a claim.
    if body.contains(".token") || first.as_ref().is_some_and(|p| p.destructures("token")) {
        return AuthPolicy::Decides;
    }
    // Compares with the input: the second parameter is referenced.
    if second.as_ref().is_some_and(|p| p.referenced_in(body)) {
        return AuthPolicy::Decides;
    }
    // The principal (first parameter) is decided on: compared with a value, templated, or passed
    // to a call that is not plain presence/logging.
    let subject = first.as_ref().map(Param::names).unwrap_or_default();
    if subject.iter().any(|name| decided_on(body, name)) {
        return AuthPolicy::Decides;
    }
    // Looks at the principal only to check it is there.
    if first.as_ref().is_some_and(|p| p.referenced_in(body)) {
        return AuthPolicy::SignedIn;
    }
    // Never looks at the principal: open when the body always allows, held when it is opaque.
    match body_constant(body) {
        Some(true) => AuthPolicy::Open,
        Some(false) => AuthPolicy::Decides,
        None => AuthPolicy::Held,
    }
}

/// One parameter of a callback: either a plain identifier or a destructuring pattern.
struct Param {
    text: String,
    is_destructuring: bool,
}

impl Param {
    /// The names this parameter binds: the identifier itself for a plain parameter, or the names a
    /// destructuring pattern introduces (`{ uid }` -> `uid`, `{ a: b }` -> `b`).
    fn names(&self) -> Vec<String> {
        if !self.is_destructuring {
            return vec![self.text.clone()];
        }
        self.text
            .trim_matches(|c| matches!(c, '{' | '}' | '[' | ']'))
            .split(',')
            .filter_map(|entry| {
                // A rename `key: local` binds the local name; a default `name = v` binds `name`.
                let bind = entry.split(':').next_back().unwrap_or(entry);
                let bind = bind.split('=').next().unwrap_or(bind);
                let name: String = bind
                    .trim()
                    .chars()
                    .take_while(|c| is_ident_char(*c))
                    .collect();
                (!name.is_empty()).then_some(name)
            })
            .collect()
    }

    /// Whether the body refers to this parameter: a plain identifier as a whole word, or any name a
    /// destructuring pattern binds.
    fn referenced_in(&self, body: &str) -> bool {
        self.names().iter().any(|name| contains_word(body, name))
    }

    /// Whether a destructuring pattern binds `name` (e.g. `{ token }`), so the callback reads it.
    fn destructures(&self, name: &str) -> bool {
        self.is_destructuring && self.names().iter().any(|n| n == name)
    }
}

/// The first two parameters of a parameter list, split at top-level commas. A TypeScript type
/// (`: T`), an optional marker (`?`) and a default (`= v`) outside a destructuring pattern are
/// stripped, so the bare parameter remains.
fn first_two_params(params: &str) -> (Option<Param>, Option<Param>) {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let bytes = params.as_bytes();
    for (i, c) in params.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            // Generic type arguments (`Map<string, number>`): keep their comma out of the split.
            '<' => depth += 1,
            '>' if depth > 0 && i > 0 && bytes[i - 1] != b'=' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&params[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&params[start..]);
    let make = |s: &str| {
        let bare = strip_param_annotations(s);
        (!bare.is_empty()).then(|| Param {
            text: bare.to_string(),
            is_destructuring: bare.starts_with('{') || bare.starts_with('['),
        })
    };
    (
        parts.first().and_then(|s| make(s)),
        parts.get(1).and_then(|s| make(s)),
    )
}

/// A parameter with its TypeScript type, optional marker and default removed, keeping a
/// destructuring pattern whole: `auth: AuthData | undefined` -> `auth`, `{ uid } = {}` -> `{ uid }`.
fn strip_param_annotations(param: &str) -> &str {
    let param = param.trim();
    let mut depth = 0i32;
    for (i, c) in param.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ':' | '=' | '?' if depth == 0 => return param[..i].trim(),
            _ => {}
        }
    }
    param
}

/// Whether the body "decides on" the subject name `name` (the principal or one it binds): the name,
/// with any `.`/`?.` member chain, appears in a template literal, is compared with a value that is
/// not `null` / `undefined` / empty, or is passed to a call other than `Boolean`, `console.*` or
/// `logger.*`.
fn decided_on(body: &str, name: &str) -> bool {
    let chars: Vec<char> = body.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let n = chars.len();
    let mut i = 0;
    while i + name.len() <= n {
        let is_word = chars[i..i + name.len()] == name[..]
            && (i == 0 || !is_ident_char(chars[i - 1]))
            && chars.get(i + name.len()).is_none_or(|c| !is_ident_char(*c));
        if !is_word {
            i += 1;
            continue;
        }
        let end = member_chain_end(&chars, i + name.len());
        if in_template(&chars, i)
            || compared_with_value(&chars, i, end)
            || passed_to_deciding_call(&chars, i)
        {
            return true;
        }
        i = end.max(i + 1);
    }
    false
}

/// The end of a `.x` / `?.x` member chain that starts at `from`.
fn member_chain_end(chars: &[char], from: usize) -> usize {
    let mut i = from;
    loop {
        let mut j = i;
        if chars.get(j) == Some(&'?') {
            j += 1;
        }
        if chars.get(j) != Some(&'.') {
            return i;
        }
        j += 1;
        let start = j;
        while chars.get(j).is_some_and(|c| is_ident_char(*c)) {
            j += 1;
        }
        if j == start {
            return i;
        }
        i = j;
    }
}

/// Whether position `at` is inside a template literal (an odd number of backticks precede it).
fn in_template(chars: &[char], at: usize) -> bool {
    chars[..at].iter().filter(|c| **c == '`').count() % 2 == 1
}

/// Whether the subject expression spanning `start..end` is an operand of a comparison whose other
/// operand is not `null` / `undefined` / an empty string.
fn compared_with_value(chars: &[char], start: usize, end: usize) -> bool {
    // The subject is the left operand: an operator follows `end`.
    if let Some((op_end, _)) = comparison_at(chars, end) {
        if !is_nullish(&operand_after(chars, op_end)) {
            return true;
        }
    }
    // The subject is the right operand: an operator ends just before `start`.
    if let Some((op_start, _)) = comparison_before(chars, start) {
        if !is_nullish(&operand_before(chars, op_start)) {
            return true;
        }
    }
    false
}

/// A comparison operator starting at or after `from` (skipping spaces): its end index and length.
fn comparison_at(chars: &[char], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    for op in ["===", "!==", "==", "!=", "<=", ">="] {
        if matches_at(chars, i, op) {
            return Some((i + op.len(), op.len()));
        }
    }
    for op in ['<', '>'] {
        if chars.get(i) == Some(&op) {
            return Some((i + 1, 1));
        }
    }
    None
}

/// A comparison operator ending just before `at` (skipping spaces): its start index and length.
fn comparison_before(chars: &[char], at: usize) -> Option<(usize, usize)> {
    let mut i = at;
    while i > 0 && chars[i - 1].is_whitespace() {
        i -= 1;
    }
    for op in ["===", "!==", "==", "!=", "<=", ">="] {
        if i >= op.len() && matches_at(chars, i - op.len(), op) {
            return Some((i - op.len(), op.len()));
        }
    }
    if i > 0 && matches!(chars[i - 1], '<' | '>') {
        // `=>` is an arrow, not a comparison; `<`/`>` alone are comparisons.
        if chars.get(i) != Some(&'=') {
            return Some((i - 1, 1));
        }
    }
    None
}

fn matches_at(chars: &[char], at: usize, op: &str) -> bool {
    let op: Vec<char> = op.chars().collect();
    at + op.len() <= chars.len() && chars[at..at + op.len()] == op[..]
}

/// The operand token starting at `from` (skipping spaces): a run of identifier, member, quote and
/// bracket characters.
fn operand_after(chars: &[char], from: usize) -> String {
    let mut i = from;
    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    let mut out = String::new();
    while let Some(&c) = chars.get(i) {
        if is_ident_char(c) || matches!(c, '.' | '?' | '\'' | '"' | '`') {
            out.push(c);
            i += 1;
        } else {
            break;
        }
    }
    out
}

/// The operand token ending at `to` (skipping spaces), scanning backwards.
fn operand_before(chars: &[char], to: usize) -> String {
    let mut i = to;
    while i > 0 && chars[i - 1].is_whitespace() {
        i -= 1;
    }
    let mut out = Vec::new();
    while i > 0 {
        let c = chars[i - 1];
        if is_ident_char(c) || matches!(c, '.' | '?' | '\'' | '"' | '`') {
            out.push(c);
            i -= 1;
        } else {
            break;
        }
    }
    out.iter().rev().collect()
}

/// Whether `operand` is `null`, `undefined` or an empty string literal.
fn is_nullish(operand: &str) -> bool {
    matches!(
        operand.trim(),
        "" | "null" | "undefined" | "''" | "\"\"" | "``"
    )
}

/// Whether the subject at `at` is an argument of a call whose callee is not `Boolean`, `console.*`
/// or `logger.*`.
fn passed_to_deciding_call(chars: &[char], at: usize) -> bool {
    let mut depth = 0i32;
    let mut i = at;
    while i > 0 {
        i -= 1;
        match chars[i] {
            ')' | ']' | '}' => depth += 1,
            '(' if depth == 0 => {
                // The enclosing bracket: a call only when an identifier/member precedes it.
                let callee = operand_before(chars, i);
                if callee.is_empty() {
                    return false;
                }
                let callee = callee.trim_start_matches('.');
                let root = callee.split(['.', '?']).next().unwrap_or(callee);
                let last = callee.rsplit(['.', '?']).next().unwrap_or(callee);
                // A control keyword (`if (...)`) or a logging/Boolean call is not a decision.
                const CONTROL: &[&str] = &[
                    "if", "for", "while", "switch", "catch", "return", "await", "typeof", "do",
                    "else", "yield", "void", "delete",
                ];
                return last != "Boolean"
                    && root != "console"
                    && root != "logger"
                    && !CONTROL.contains(&root);
            }
            '(' | '[' | '{' => depth -= 1,
            _ => {}
        }
    }
    false
}

/// A constant callback body: `true`, `false`, or `Promise.resolve(true | false)`, with an optional
/// `{ return ... }` wrapper. `None` when the body is not a recognised constant.
fn body_constant(body: &str) -> Option<bool> {
    let body = body.trim();
    let inner = body
        .strip_prefix('{')
        .and_then(|b| b.strip_suffix('}'))
        .unwrap_or(body)
        .trim();
    let inner = inner.strip_prefix("return").map_or(inner, str::trim_start);
    match inner.trim_end_matches(';').trim() {
        "true" | "Promise.resolve(true)" => Some(true),
        "false" | "Promise.resolve(false)" => Some(false),
        _ => None,
    }
}

/// Whether `word` appears in `text` as a whole identifier (not as part of a longer one).
fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().last();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_ident_char) && !after.is_some_and(is_ident_char)
    })
}

/// Admin SDK receivers a write call can be reached through.
const WRITE_CHAIN_MARKERS: &[&str] = &[
    ".collection(",
    ".doc(",
    ".ref(",
    ".child(",
    ".file(",
    "getFirestore(",
    "firestore()",
    "getDatabase(",
    "database()",
    "getStorage(",
    "bucket(",
];

const WRITE_METHODS: &[&str] = &[
    ".set(", ".update(", ".delete(", ".add(", ".create(", ".push(", ".remove(",
];

/// Whether `text` performs an Admin SDK write: a write method on a Firestore, Realtime Database
/// or Storage chain, a batch or transaction write, a batch commit, or `runTransaction(`.
pub(crate) fn writes_with_admin_sdk(text: &str) -> bool {
    if text.contains("runTransaction(") || text.contains("batch.commit(") {
        return true;
    }
    // Identifiers bound to an Admin SDK chain: `const ref = db.collection('x').doc();`.
    let mut bound: Vec<String> = Vec::new();
    for keyword in ["const ", "let ", "var "] {
        for (at, _) in text.match_indices(keyword) {
            let rest = &text[at + keyword.len()..];
            let name: String = rest.chars().take_while(|c| is_ident_char(*c)).collect();
            if name.is_empty() {
                continue;
            }
            let statement: String = rest.chars().take(300).take_while(|c| *c != ';').collect();
            if WRITE_CHAIN_MARKERS.iter().any(|m| statement.contains(m)) {
                bound.push(name);
            }
        }
    }
    for method in WRITE_METHODS {
        for (at, _) in text.match_indices(method) {
            let before = &text[..at];
            let receiver: String = before
                .chars()
                .rev()
                .take_while(|c| is_ident_char(*c))
                .collect::<Vec<char>>()
                .into_iter()
                .rev()
                .collect();
            if matches!(receiver.as_str(), "batch" | "transaction" | "tx" | "trx")
                || bound.contains(&receiver)
            {
                return true;
            }
            let start = before.char_indices().rev().nth(400).map_or(0, |(i, _)| i);
            let window = &before[start..];
            let window = window.rsplit(';').next().unwrap_or(window);
            if WRITE_CHAIN_MARKERS.iter().any(|m| window.contains(m)) {
                return true;
            }
        }
    }
    false
}

/// A document or collection path built from the caller's input: `.doc(request.data.id)`.
pub(crate) fn uses_caller_supplied_id(text: &str) -> bool {
    [".doc(", ".collection(", ".child(", ".ref("]
        .iter()
        .any(|call| {
            text.match_indices(call).any(|(at, _)| {
                let rest = &text[at + call.len()..];
                let mut depth = 1usize;
                let mut end = rest.len().min(300);
                for (i, c) in rest.char_indices().take(300) {
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                end = i;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let args = &rest[..end];
                contains_token(args, "data.") || args.contains("request.data")
            })
        })
}

/// Whether a callable handler reads the caller's identity: `request.auth`, `context.auth`, an
/// `auth` destructured from the request or from the parameter list.
pub(crate) fn references_auth(params: &str, body: &str) -> bool {
    let mut names: Vec<String> = ["request", "context", "req", "ctx"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    names.extend(
        params
            .split(|c: char| !is_ident_char(c))
            .filter(|w| !w.is_empty())
            .map(str::to_string),
    );
    let reads_member = names.iter().any(|n| {
        let needle = format!("{n}.auth");
        body.match_indices(&needle).any(|(i, _)| {
            let before_ok = body[..i]
                .chars()
                .last()
                .is_none_or(|c| !is_ident_char(c) && c != '.');
            let after = body[i + needle.len()..].chars().next();
            before_ok && after.is_none_or(|c| !is_ident_char(c) && c != '(')
        })
    });
    if reads_member {
        return true;
    }
    // `{ auth, data }` in the parameter list.
    if params
        .split(|c: char| !is_ident_char(c))
        .any(|w| w == "auth")
    {
        return true;
    }
    // `const { auth } = request;`
    body.match_indices('}').any(|(i, _)| {
        let after = body[i + 1..].trim_start();
        let Some(rest) = after.strip_prefix('=') else {
            return false;
        };
        let source_name: String = rest
            .trim_start()
            .chars()
            .take_while(|c| is_ident_char(*c))
            .collect();
        if !names.contains(&source_name) {
            return false;
        }
        let open = body[..i].rfind('{').unwrap_or(0);
        body[open..i]
            .split(|c: char| !is_ident_char(c))
            .any(|w| w == "auth")
    })
}

/// A helper whose name says it checks authentication: `requireAuth`, `assertAuthenticated`,
/// `authGuard`.
pub(crate) fn calls_auth_helper(body: &str) -> bool {
    let mut idents: Vec<String> = Vec::new();
    for (at, _) in body.match_indices('(') {
        let name: String = body[..at]
            .chars()
            .rev()
            .take_while(|c| is_ident_char(*c))
            .collect::<Vec<char>>()
            .into_iter()
            .rev()
            .collect();
        if !name.is_empty() {
            idents.push(name.to_ascii_lowercase());
        }
    }
    idents.iter().any(|n| auth_helper_name(n))
}

fn auth_helper_name(lower: &str) -> bool {
    let after = |prefixes: &[&str], then: &[&str]| {
        prefixes.iter().any(|p| {
            lower
                .find(p)
                .is_some_and(|i| then.iter().any(|t| lower[i + p.len()..].contains(t)))
        })
    };
    after(&["require", "assert", "ensure", "check"], &["auth"])
        || after(&["auth"], &["require", "guard", "check"])
}

/// A wrapper whose name mentions authentication (`withAuth`, `authenticated`).
pub(crate) fn auth_wrapper(name: &str) -> bool {
    name.to_ascii_lowercase().contains("auth")
}

/// The module handles third-party webhooks: a signature check is the authentication.
pub(crate) fn handles_webhooks(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    [
        "constructevent(",
        "webhooks.",
        "verifysignature",
        "timingsafeequal(",
        "x-hub-signature",
        "x-signature",
        // Twilio: the SDK's signature check and the header it reads.
        "validaterequest",
        "x-twilio-signature",
        "svix",
        "hmac",
    ]
    .iter()
    .any(|t| lower.contains(t))
}

/// Function names and paths that mark a deliberately public endpoint (design 7.10).
pub(crate) fn name_is_exempt(name: &str, path: &str) -> bool {
    const TOKENS: &[&str] = &[
        "webhook",
        "hook",
        "callback",
        "health",
        "ping",
        "sitemap",
        "robots",
        "og",
        "image",
        "thumbnail",
        "cron",
        "scheduled",
    ];
    let haystack = format!("{name} {path}").to_ascii_lowercase();
    TOKENS.iter().any(|t| haystack.contains(t))
}

/// An `invoker` option that is not `"public"`: IAM already limits who may call the function.
pub(crate) fn invoker_is_restricted(options: Option<&str>) -> bool {
    let Some(options) = options else {
        return false;
    };
    let Some(at) = options.find("invoker") else {
        return false;
    };
    let rest = options[at + "invoker".len()..].trim_start();
    let Some(value) = rest.strip_prefix(':') else {
        return false;
    };
    let value = value.trim_start();
    match value.chars().next() {
        Some('"' | '\'') => {
            let inner: String = value[1..]
                .chars()
                .take_while(|c| *c != '"' && *c != '\'')
                .collect();
            inner != "public"
        }
        Some('[') => true,
        _ => false,
    }
}
