//! `EffectCleanupChecker`: the deterministic edge of `JAVASCRIPT-REACT-EFFECT-CLEANUP-1` ("an
//! effect that starts something returns the function that stops it").
//!
//! Registered in [`crate::arch_checker::all_checkers`] together with the corpus rule
//! `crates/rules/principles/javascript/react/javascript-react-effect-cleanup-1.toml`.
//!
//! # What it proves
//!
//! A `useEffect` or `useLayoutEffect` (imported from React or Preact's hooks) whose callback is a
//! synchronous function with a block body that, in its own body, starts long-lived work and has
//! no `return` that hands React a value. Long-lived work is one of:
//!
//! - `setInterval(...)` (also `window.setInterval`, `globalThis.setInterval`);
//! - `<target>.addEventListener(...)`;
//! - `<source>.subscribe(...)` (a Supabase realtime channel, an RxJS observable, a store);
//! - the auth and snapshot listeners `onAuthStateChange`, `onAuthStateChanged`,
//!   `onIdTokenChanged` and `onSnapshot`, which return their own unsubscribe handle;
//! - `new WebSocket(...)` and `new EventSource(...)`.
//!
//! React runs the effect again on every dependency change and twice on mount in development, and
//! it can only stop what the effect started by calling the function the effect returns. With no
//! return, every run adds another interval, listener or connection that outlives the component.
//!
//! # The law: false-negative, never false-positive
//!
//! Each of these stays quiet, because the tree alone cannot show the work leaks:
//!
//! - any `return <value>` in the callback's own body (a cleanup function, a returned unsubscribe
//!   handle, anything): the checker does not judge whether the cleanup is complete;
//! - an expression-bodied arrow (`useEffect(() => store.subscribe(fn))`), which returns the
//!   subscription's own result;
//! - an `async` callback (it returns a promise, a different fault the semantic read owns);
//! - work started only inside a nested function (a `.then` callback, a handler);
//! - the matching stop call (`clearInterval`, `removeEventListener`, `unsubscribe`,
//!   `removeChannel`, `close`) anywhere in the callback, nested functions included;
//! - a handle stored on a member (`timer.current = setInterval(...)`), which another effect may
//!   clear; the same when the start is bound to a name first and that name is later assigned to
//!   a member or an outer variable, or passed as a call argument (`setSocket(ws)`), in the
//!   callback;
//! - work that the component stops outside the effect (the same listener removed, the same named
//!   channel stopped), and a stream that ends by itself (`take(1)`);
//! - `addEventListener` with `{ once: true }`, with a signal that someone outside the effect may
//!   abort, or on an object the callback itself created with `new` or `document.createElement`;
//! - `setTimeout`: a one-shot timer is often harmless, so it is left to the semantic read;
//! - a `useEffect` that does not come from React, and test, story, generated, vendored and
//!   minified files.
//!
//! A listener on an object that may go away with the component (an element, a prop), and a
//! `subscribe` call that shows no callback, are held as [`ViolationGrade::Review`].
//!
//! # Judgment stays with the semantic pass
//!
//! The rule is wider than these shapes (a one-shot timeout that sets state after unmount, an
//! observer, a third-party widget, a fetch with no abort). So the checker opts into
//! [`ArchChecker::advisory_coexisting`] and the rule id stays in the semantic prompt, while
//! [`ArchChecker::defects_need_review`] is `true` (owner ruling, 2026-11-15): the findings are
//! review-only, never a hard CI fail, until the checker has run on real repositories.
//!
//! # Severity
//!
//! Always [`SEVERITY_MEDIUM`], matching the corpus rule's `min_severity`/`max_severity`.

mod lifetime;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use tree_sitter::{Node, Tree};

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use crate::extract::clone::classify_path;
use crate::extract::ecma_walk::{
    function_name, import_bindings, is_function_like, line, named_children, namespace_imports,
    parse_path, text,
};
use crate::extract::paths::emitted_js_paths;
use crate::extract::SourceLang;

use lifetime::Options;

pub const RULE_EFFECT_CLEANUP: &str = "JAVASCRIPT-REACT-EFFECT-CLEANUP-1";

const RULE_IDS: &[&str] = &[RULE_EFFECT_CLEANUP];

const INTEREST_GLOBS: &[&str] = &[
    "**/*.jsx", "**/*.tsx", "**/*.js", "**/*.ts", "**/*.mjs", "**/*.mts",
];

/// Modules whose `useEffect` and `useLayoutEffect` have React's cleanup contract.
const REACT_MODULES: &[&str] = &["react", "preact/hooks", "preact/compat"];

/// The effect hooks whose callback may return a cleanup function.
const EFFECT_HOOKS: &[&str] = &["useEffect", "useLayoutEffect"];

/// Method names that register a listener or subscription and return or require a stop.
const SUBSCRIBE_METHODS: &[&str] = &[
    "subscribe",
    "onAuthStateChange",
    "onAuthStateChanged",
    "onIdTokenChanged",
    "onSnapshot",
];

/// Constructors that open a connection the effect must close.
const CONNECTION_CONSTRUCTORS: &[&str] = &["WebSocket", "EventSource"];

/// Calls that stop long-lived work. Seeing one anywhere in the callback means the author handled
/// the lifetime some other way, so the effect is not reported.
const STOP_CALLS: &[&str] = &[
    "clearInterval",
    "removeEventListener",
    "unsubscribe",
    "removeChannel",
    "removeAllChannels",
    "close",
    "abort",
    "disconnect",
    "destroy",
    "dispose",
    "terminate",
    "teardown",
    "leave",
    "off",
    "removeAllListeners",
];

pub struct EffectCleanupChecker;

impl ArchChecker for EffectCleanupChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let emitted = emitted_js_paths(repo.files);
        let mut out = Vec::new();
        for (path, source) in repo.files {
            let readable = matches!(
                classify_path(path, &emitted),
                Ok(SourceLang::TypeScript | SourceLang::Tsx | SourceLang::JavaScript)
            );
            // The text test is a cheap pre-filter; the import check below is the real one.
            if !readable || !(source.contains("useEffect") || source.contains("useLayoutEffect")) {
                continue;
            }
            let Some(tree) = parse_path(path, source) else {
                continue;
            };
            let hooks = EffectHooks::read(&tree, source);
            if hooks.is_empty() {
                continue;
            }
            out.extend(violations_in_tree(path, source, &tree, &hooks));
        }
        out.sort_by(|a, b| (a.file.as_str(), a.line).cmp(&(b.file.as_str(), b.line)));
        out
    }

    /// The rule's judgment half (one-shot timers, observers, widgets, fetches) stays in the
    /// semantic prompt.
    fn advisory_coexisting(&self) -> bool {
        true
    }

    /// Review-only until the checker has run on real repositories (owner ruling, 2026-11-15).
    fn defects_need_review(&self) -> bool {
        true
    }
}

/// The local names under which a file reaches React's effect hooks.
struct EffectHooks {
    locals: HashSet<String>,
    /// Default and namespace imports of a React module (`React.useEffect`).
    namespaces: HashSet<String>,
}

impl EffectHooks {
    fn read(tree: &Tree, source: &str) -> Self {
        let mut hooks = Self {
            locals: HashSet::new(),
            namespaces: HashSet::new(),
        };
        for (local, binding) in import_bindings(tree, source) {
            if !REACT_MODULES.contains(&binding.specifier.as_str()) || binding.type_only {
                continue;
            }
            if EFFECT_HOOKS.contains(&binding.origin.as_str()) {
                hooks.locals.insert(local);
            } else if binding.origin == "default" {
                hooks.namespaces.insert(local);
            }
        }
        for (local, specifier) in namespace_imports(tree, source) {
            if REACT_MODULES.contains(&specifier.as_str()) {
                hooks.namespaces.insert(local);
            }
        }
        hooks
    }

    fn is_empty(&self) -> bool {
        self.locals.is_empty() && self.namespaces.is_empty()
    }

    /// Whether `callee` is an effect hook (`useEffect`, an alias of it, or `React.useEffect`).
    fn is_effect(&self, callee: Node<'_>, source: &str) -> bool {
        match callee.kind() {
            "identifier" => self.locals.contains(text(callee, source)),
            "member_expression" => {
                let object = callee.child_by_field_name("object");
                let property = callee.child_by_field_name("property");
                matches!((object, property), (Some(o), Some(p))
                    if o.kind() == "identifier"
                        && self.namespaces.contains(text(o, source))
                        && EFFECT_HOOKS.contains(&text(p, source)))
            }
            _ => false,
        }
    }
}

fn violations_in_tree(
    path: &str,
    source: &str,
    tree: &Tree,
    hooks: &EffectHooks,
) -> Vec<ArchViolation> {
    let mut out = Vec::new();
    // Names of the module, which live longer than any component.
    let mut module_names: HashSet<String> = import_bindings(tree, source)
        .into_iter()
        .map(|(local, _)| local)
        .collect();
    for statement in named_children(tree.root_node()) {
        for declarator in named_children(statement) {
            if declarator.kind() == "variable_declarator" {
                if let Some(name) = declarator.child_by_field_name("name") {
                    module_names.insert(text(name, source).to_string());
                }
            }
        }
    }
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
        if node.kind() != "call_expression" {
            continue;
        }
        let Some(callee) = node.child_by_field_name("function") else {
            continue;
        };
        if !hooks.is_effect(callee, source) {
            continue;
        }
        if let Some(v) = check_effect(path, source, node, &module_names) {
            out.push(v);
        }
    }
    out
}

/// One long-lived start found in an effect body.
struct Start {
    name: String,
    line: usize,
    grade: ViolationGrade,
}

fn check_effect(
    path: &str,
    source: &str,
    call: Node<'_>,
    module_names: &HashSet<String>,
) -> Option<ArchViolation> {
    let args = named_children(call.child_by_field_name("arguments")?);
    let callback = *args.first()?;
    if !matches!(
        callback.kind(),
        "arrow_function" | "function_expression" | "function"
    ) {
        return None;
    }
    if is_async(callback) {
        return None;
    }
    let body = callback.child_by_field_name("body")?;
    if body.kind() != "statement_block" {
        return None;
    }

    // Anything that stops work, anywhere in the callback, means the lifetime is handled.
    if subtree(body).any(|n| is_stop_call(n, source)) {
        return None;
    }

    let mut starts = Vec::new();
    let mut created_locally: HashSet<String> = HashSet::new();
    for node in own_body(body) {
        match node.kind() {
            "return_statement" if named_children(node).iter().any(|c| !is_nothing(*c, source)) => {
                return None;
            }
            "variable_declarator" => {
                if let (Some(name), Some(value)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("value"),
                ) {
                    if name.kind() == "identifier" && is_own_object(value, source) {
                        created_locally.insert(text(name, source).to_string());
                    }
                }
            }
            // `socket.current = new WebSocket(url)`, then a listener on `socket.current`.
            "assignment_expression" => {
                if let (Some(left), Some(right)) = (
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                ) {
                    if is_own_object(right, source) {
                        created_locally.insert(text(left, source).to_string());
                    }
                }
            }
            "call_expression" => {
                if let Some(mut start) = start_call(node, source, body, &created_locally) {
                    if lifetime::stopped_outside(node, callback, source) {
                        continue;
                    }
                    if start.name == "addEventListener" && start.grade == ViolationGrade::Defect {
                        start.grade = lifetime::listener_grade(
                            lifetime::receiver(node),
                            body,
                            module_names,
                            source,
                        );
                    }
                    starts.push(start);
                }
            }
            "new_expression" => {
                let ctor = node.child_by_field_name("constructor");
                if let Some(c) = ctor.filter(|c| c.kind() == "identifier") {
                    let name = text(c, source);
                    if CONNECTION_CONSTRUCTORS.contains(&name) && !handed_off(node, body, source) {
                        starts.push(Start {
                            name: name.to_string(),
                            line: line(node),
                            grade: ViolationGrade::Defect,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    let first = starts
        .into_iter()
        .min_by_key(|s| (s.grade != ViolationGrade::Defect, s.line))?;
    let owner = enclosing_function_name(call, source)
        .map(|n| format!("`{n}`"))
        .unwrap_or_else(|| "this module".to_string());
    let consequence = match (first.grade, first.name.as_str()) {
        (ViolationGrade::Defect, _) => {
            "so React cannot stop it: every re-run of the effect and every remount adds another \
             one, and it keeps running after the component unmounts"
        }
        (_, "addEventListener") => {
            "and nothing here shows that the object goes away with the component. If it lives \
             longer, or the effect runs again, listeners pile up"
        }
        _ => {
            "and nothing here shows whether the call starts something that goes on by itself. If \
             it does, it keeps running after the component unmounts"
        }
    };
    Some(ArchViolation {
        grade: first.grade,
        rule_id: RULE_EFFECT_CLEANUP.to_string(),
        file: path.to_string(),
        line: line(call),
        object: Some(first.name.clone()),
        message: format!(
            "The effect at line {effect_line} in {owner} starts `{name}` (line {start_line}) and \
             returns no cleanup function, {consequence}. Return a function that stops it (for example `clearInterval`, \
             `removeEventListener`, `unsubscribe` or `removeChannel`).",
            effect_line = line(call),
            name = first.name,
            start_line = first.line,
        ),
        severity: SEVERITY_MEDIUM,
    })
}

/// Every node under `node`, itself included (nested functions too).
fn subtree(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut stack = vec![node];
    std::iter::from_fn(move || {
        let n = stack.pop()?;
        let mut cursor = n.walk();
        let children: Vec<Node<'_>> = n.children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
        Some(n)
    })
}

/// The nodes of a function body that run when the function itself runs: every descendant except
/// the insides of nested functions (and of nested classes, whose methods are functions).
fn own_body(body: Node<'_>) -> Vec<Node<'_>> {
    let mut out = Vec::new();
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        out.push(n);
        if n.id() != body.id() && (is_function_like(n) || n.kind() == "class_body") {
            continue;
        }
        let mut cursor = n.walk();
        let children: Vec<Node<'_>> = n.children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// `async () => {}` and `async function () {}` both open with an anonymous `async` token.
fn is_async(function: Node<'_>) -> bool {
    function.child(0).is_some_and(|c| c.kind() == "async")
}

/// A return argument that hands React nothing to call: `undefined`, `null`, `void 0`, `false`.
fn is_nothing(node: Node<'_>, source: &str) -> bool {
    match node.kind() {
        "undefined" | "null" | "false" | "true" | "number" | "string" => true,
        "identifier" => text(node, source) == "undefined",
        "unary_expression" => text(node, source).starts_with("void"),
        _ => false,
    }
}

/// The method or function name a call invokes (`clearInterval`, `x.y.unsubscribe` -> `unsubscribe`).
fn called_name<'s>(call: Node<'_>, source: &'s str) -> Option<&'s str> {
    let callee = call.child_by_field_name("function")?;
    match callee.kind() {
        "identifier" => Some(text(callee, source)),
        "member_expression" => callee
            .child_by_field_name("property")
            .map(|p| text(p, source)),
        _ => None,
    }
}

fn is_stop_call(node: Node<'_>, source: &str) -> bool {
    node.kind() == "call_expression"
        && called_name(node, source).is_some_and(|name| STOP_CALLS.contains(&name))
}

/// A value an effect creates for itself and nobody else holds: `new Image()`,
/// `document.createElement('script')`. Listeners on it go away with it. A connection counts too:
/// it is a start of its own, and closing it ends its listeners.
fn is_own_object(value: Node<'_>, source: &str) -> bool {
    match value.kind() {
        "new_expression" => true,
        "call_expression" => value
            .child_by_field_name("function")
            .is_some_and(|f| text(f, source) == "document.createElement"),
        _ => false,
    }
}

/// Nodes that carry a value along to whatever holds them (`{ timer: setInterval(..) }`).
const VALUE_WRAPPERS: &[&str] = &[
    "parenthesized_expression",
    "ternary_expression",
    "binary_expression",
    "as_expression",
    "satisfies_expression",
    "non_null_expression",
    "pair",
    "object",
    "array",
];

/// Whether the handle a start returns leaves the effect for someone else to stop: stored on a
/// member, assigned to a variable declared outside the callback, passed as a call argument, or
/// bound to a name that later goes one of these ways.
fn handed_off(start: Node<'_>, body: Node<'_>, source: &str) -> bool {
    let mut held = start;
    while let Some(parent) = held.parent().filter(|p| VALUE_WRAPPERS.contains(&p.kind())) {
        held = parent;
    }
    let Some(parent) = held.parent() else {
        return false;
    };
    match parent.kind() {
        // `setSocket(new WebSocket(url))`, `cleanups.current.push(store.subscribe(f))`.
        "arguments" => true,
        "assignment_expression" | "augmented_assignment_expression" => {
            parent
                .child_by_field_name("right")
                .is_some_and(|r| r.id() == held.id())
                && parent.child_by_field_name("left").is_some_and(|l| {
                    l.kind() == "member_expression"
                        || (l.kind() == "identifier" && !declared_in(body, text(l, source), source))
                })
        }
        "variable_declarator" => {
            let Some(name) = parent
                .child_by_field_name("name")
                .filter(|n| n.kind() == "identifier")
            else {
                return false;
            };
            let name = text(name, source);
            subtree(body).any(|n| escapes_as(n, name, body, source))
        }
        _ => false,
    }
}

/// Whether `node` hands the identifier `name` to code outside the effect's own straight line.
fn escapes_as(node: Node<'_>, name: &str, body: Node<'_>, source: &str) -> bool {
    let is_name = |n: Node<'_>| n.kind() == "identifier" && text(n, source) == name;
    match node.kind() {
        "assignment_expression" => {
            let right_is_name = node.child_by_field_name("right").is_some_and(is_name);
            right_is_name
                && node.child_by_field_name("left").is_some_and(|l| {
                    l.kind() == "member_expression"
                        || (l.kind() == "identifier" && !declared_in(body, text(l, source), source))
                })
        }
        "arguments" => named_children(node).into_iter().any(is_name),
        _ => false,
    }
}

/// Whether `name` is declared with `const`, `let` or `var` anywhere in the callback body.
fn declared_in(body: Node<'_>, name: &str, source: &str) -> bool {
    subtree(body).any(|n| {
        n.kind() == "variable_declarator"
            && n.child_by_field_name("name")
                .is_some_and(|d| d.kind() == "identifier" && text(d, source) == name)
    })
}

fn start_call(
    call: Node<'_>,
    source: &str,
    body: Node<'_>,
    created_locally: &HashSet<String>,
) -> Option<Start> {
    let callee = call.child_by_field_name("function")?;
    let name = called_name(call, source)?;
    let mut grade = ViolationGrade::Defect;
    let receiver = lifetime::receiver(call);
    let starts = match name {
        "setInterval" => match callee.kind() {
            "identifier" => true,
            "member_expression" => callee
                .child_by_field_name("object")
                .is_some_and(|o| matches!(text(o, source), "window" | "globalThis" | "self")),
            _ => false,
        },
        "addEventListener" => {
            let local = receiver.is_some_and(|r| created_locally.contains(text(r, source)));
            match lifetime::listener_options(call, body, source) {
                Options::Stops => false,
                Options::Unseen => {
                    grade = ViolationGrade::Review;
                    !local
                }
                Options::Plain => !local,
            }
        }
        // `subscribe` alone is too common a bare name; the modular Firebase listeners are bare
        // calls (`onSnapshot(query, cb)`), so those names count without a receiver.
        "subscribe" => {
            grade = lifetime::subscribe_grade(call, source);
            receiver.is_some_and(|r| !lifetime::needs_no_stop(r, source))
        }
        _ => SUBSCRIBE_METHODS.contains(&name),
    };
    let receiver_kept = name != "addEventListener"
        && receiver.is_some_and(|r| lifetime::receiver_is_handed_off(r, body, source));
    if !starts || handed_off(call, body, source) || receiver_kept {
        return None;
    }
    Some(Start {
        name: name.to_string(),
        line: line(call),
        grade,
    })
}

/// The component or hook the effect is declared in.
fn enclosing_function_name<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let mut current = node.parent();
    while let Some(n) = current {
        if is_function_like(n) {
            if let Some(name) = function_name(n, source) {
                return Some(name);
            }
        }
        current = n.parent();
    }
    None
}
