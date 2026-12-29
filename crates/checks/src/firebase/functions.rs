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

use super::{claims, policy_use};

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
    /// It gives rights to a person whom the request names, and asks nobody before ([`claims`]). For an
    /// app its routes say it, and they can stand in every file ([`routes_give_rights`]).
    pub gives_rights: bool,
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

pub(super) fn text<'s>(node: Node<'_>, source: &'s str) -> &'s str {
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

pub(super) fn is_function_node(node: Node<'_>) -> bool {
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
    let gives_rights = function_node
        .is_some_and(|f| claims::handler_gives_rights(kind, f, wrapper.as_deref(), decls, source));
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
        gives_rights,
    })
}

/// Whether a route of an app in this file gives rights to a person whom the request names.
pub(crate) fn routes_give_rights(path: &str, source: &str) -> bool {
    let tree = dialect_for(path).and_then(|dialect| ecma::parse(dialect, source));
    tree.is_some_and(|tree| {
        let root = tree.root_node();
        claims::routes_give_rights(root, &declarations(root, source), source)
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

pub(super) fn is_ident_char(c: char) -> bool {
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
        // `const name: AppCheck = ...`: the type stands between the name and the `=`.
        let after = after.trim_start();
        let after = match after.strip_prefix(':') {
            Some(typed) => typed.trim_start_matches(|c: char| {
                is_ident_char(c) || c.is_whitespace() || matches!(c, '.' | '|')
            }),
            None => after,
        };
        let Some(rest) = after.strip_prefix('=') else {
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
                None => AuthPolicy::Decides,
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

/// Classify an `authPolicy` value. `isSignedIn()` is a sign-in gate; an in-place callback (arrow,
/// `function` expression or method body) is classified by [`classify_callback`]; anything else is
/// a name defined elsewhere, which this does not read, so [`AuthPolicy::Decides`].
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
        None => AuthPolicy::Decides,
    }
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
        let (body, _) = balanced(after_return_type(after), '{', '}')?;
        return Some((params, body));
    }
    // Arrow: `params => body` (params may or may not be parenthesised).
    if let Some((params, body)) = split_arrow(value) {
        return Some((params, body.to_string()));
    }
    // Method written in place: `(params) { body }`.
    if value.starts_with('(') {
        let (params, after) = balanced(value, '(', ')')?;
        let (body, _) = balanced(after_return_type(after), '{', '}')?;
        return Some((params, body));
    }
    None
}

/// The text behind a parameter list without the return type (`: boolean`), so that it starts at the
/// body.
fn after_return_type(after: &str) -> &str {
    let after = after.trim_start();
    match after.strip_prefix(':') {
        Some(typed) => typed.find('{').map_or("", |body| &typed[body..]),
        None => after,
    }
}

/// Split an arrow function (`(a, b): type => body` or `a => body`) into its parameters and its body.
/// `None` when the value is no arrow function.
fn split_arrow(value: &str) -> Option<(String, &str)> {
    if value.starts_with('(') {
        let (params, after) = balanced(value, '(', ')')?;
        let (return_type, body) = after.split_once("=>")?;
        let return_type = return_type.trim();
        let is_type = return_type.starts_with(':') && !return_type.contains('{');
        return (return_type.is_empty() || is_type).then(|| (params, body.trim()));
    }
    let (param, body) = value.split_once("=>")?;
    let param = param.trim();
    (!param.is_empty() && param.chars().all(is_ident_char))
        .then(|| (param.to_string(), body.trim()))
}

/// The substring between the first `open` and its matching `close`, and the text after the
/// `close`. `open` must be the first non-space character.
pub(super) fn balanced(text: &str, open: char, close: char) -> Option<(String, &str)> {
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

/// Classify an in-place callback by what its body does. It decides when it reads a claim
/// (`.token`, or a destructured `token` off the first parameter), when it uses the input (its
/// second parameter) and when [`policy_use::decides_by`] finds that it decides by the caller: a
/// comparison with a fixed id, a lookup in a list or a call to another function. A log line is no
/// decision. Otherwise it is [`AuthPolicy::SignedIn`] when it looks at its first parameter and
/// [`AuthPolicy::Open`] when it does not.
fn classify_callback(params: &str, body: &str) -> AuthPolicy {
    let mut params = policy_use::split_top(params, ',').into_iter();
    let first = policy_use::without_type(params.next().unwrap_or_default());
    let caller = policy_use::bound_names(first);
    let input = policy_use::bound_names(params.next().unwrap_or_default());
    let deciding = policy_use::without_logging(body);
    let is_pattern = first.starts_with(['{', '[']);
    if deciding.contains(".token")
        || (is_pattern && contains_word(first, "token"))
        || input.iter().any(|name| contains_word(&deciding, name))
        || policy_use::decides_by(&caller, &deciding)
    {
        return AuthPolicy::Decides;
    }
    // A pattern fails for a caller who is not there, so it lets in signed in users only.
    if is_pattern || caller.iter().any(|name| contains_word(body, name)) {
        AuthPolicy::SignedIn
    } else {
        AuthPolicy::Open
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
