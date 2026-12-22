//! What one JavaScript or TypeScript file says, as owned facts: its functions, the calls each
//! function makes, what flows into each call, the conditions that refuse a request, and the
//! file's imports and exports. Nothing here knows about Next.js or about access: [`super::flow`]
//! follows these facts from file to file.
//!
//! The tree of a file is walked once and dropped. A value is followed by name inside one
//! function: `const user = session?.user` makes `user` depend on whatever `session` depends on.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use tree_sitter::Node;

use super::function::build;
use crate::extract::ecma_walk::{
    descendants, function_name, import_bindings, is_function_like, line, named_children,
    namespace_imports, parse_path, text, unquote,
};

/// What a value depends on: a call of the same function (its index in [`Func::calls`]) or one of
/// the function's parameter slots (counted down from the top, see [`param_dep`]).
pub(super) type Dep = usize;

/// Parameter slots beyond this one are not told apart.
pub(super) const MAX_PARAMS: usize = 64;

/// One name a caller can fill: a whole parameter, or one key of a destructured one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Slot {
    pub position: usize,
    pub key: Option<String>,
    pub name: String,
}

/// The [`Dep`] of parameter slot `index`.
pub(super) fn param_dep(index: usize) -> Dep {
    usize::MAX - index.min(MAX_PARAMS - 1)
}

/// The parameter slot a [`Dep`] names, when it names one.
pub(super) fn dep_param(dep: Dep) -> Option<usize> {
    let index = usize::MAX - dep;
    (index < MAX_PARAMS).then_some(index)
}

/// One argument: what it depends on, and its shape as far as a value handed from function to
/// function needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Arg {
    pub deps: BTreeSet<Dep>,
    pub shape: Shape,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shape {
    /// `supabase` or `ctx.db`.
    Path(Vec<String>),
    /// A call written in place, or awaited in place.
    Call(usize),
    /// `{ supabase, id }`, by key.
    Object(Vec<(String, Arg)>),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CallKind {
    Call,
    New,
    /// `<InvoiceList ... />`.
    Jsx,
    /// A function of the file or an import handed to another call by name: `withAuth(listAll)`.
    Passed,
}

/// One call.
#[derive(Debug, Clone)]
pub(super) struct Call {
    pub kind: CallKind,
    /// `db.select().from(t)` gives `["db", "select", "from"]`; an unnamed start gives `"?"`.
    pub path: Vec<String>,
    pub line: usize,
    pub at: usize,
    /// The call whose result this call is made on (`select()` for `from(...)` above).
    pub on: Option<usize>,
    pub args: Vec<Arg>,
    /// Every string the arguments write directly (never inside a nested function).
    pub strings: Vec<String>,
    /// The text of the first argument when it is a string or a template, else empty.
    pub first_text: String,
    /// The arguments' source text, cut at a sane length.
    pub args_text: String,
    pub arg_deps: BTreeSet<Dep>,
    /// The calls this call is written inside, as (a part of) a function handed to them or as a
    /// JSX child of them.
    pub inside: Vec<usize>,
}

impl Call {
    pub(super) fn last(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }
    pub(super) fn root(&self) -> &str {
        self.path.first().map_or("", String::as_str)
    }
}

/// How a branch turns a request away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Refusal {
    /// The function ends early: only this function's own work is protected.
    Return,
    /// A throw or a Next.js interrupt (`redirect`, `notFound`): the callers stop too.
    Throw,
}

/// One condition.
#[derive(Debug, Clone)]
pub(super) struct Cond {
    pub deps: BTreeSet<Dep>,
    /// Set when one of the branches ends the function.
    pub refuses: Option<Refusal>,
    /// Bytes that only run when the condition was read: what stands in the branches.
    pub covers: Vec<Range<usize>>,
    /// The condition compares two values (`token !== secret`), so it is more than "is it there".
    pub compares: bool,
}

/// One function, or the initializer of a top level constant.
#[derive(Debug, Clone, Default)]
pub(super) struct Func {
    pub name: String,
    pub line: usize,
    pub calls: Vec<Call>,
    pub conds: Vec<Cond>,
    /// What the returned values depend on.
    pub returns: BTreeSet<Dep>,
    /// Variable to the call that produced it.
    pub var_calls: HashMap<String, usize>,
    /// Variable to the plain path it was given (`const inv = db.invoice`).
    pub var_paths: HashMap<String, Vec<String>>,
    pub params: Vec<Slot>,
    /// A `catch` of its own answers "no": `catch { return false }`.
    pub catches: bool,
    /// Names taken out of a module loaded in place, with the position of that `import(...)`.
    pub dynamic_names: Vec<(String, usize)>,
    /// Names bound inside the function, parameters included.
    pub locals: HashSet<String>,
    /// Every name and string in the text that may say which key or secret is used.
    pub key_words: BTreeSet<String>,
    /// The function has a `'use server'` directive of its own.
    pub inline_action: bool,
    /// The syntax tree of the function has an error in it.
    pub damaged: bool,
    /// The initializer of a constant that is a plain value, not a function.
    pub is_value: bool,
    /// Set when the value is only another name (`export const proxy = guard`).
    pub alias: Option<String>,
    /// The names this function's text calls `use...` hooks by, for a check in the browser.
    pub hooks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Export {
    Local(String),
    From { specifier: String, origin: String },
}

#[derive(Debug, Clone, Default)]
pub(super) struct FileFacts {
    pub use_client: bool,
    pub use_server: bool,
    pub funcs: Vec<Func>,
    pub by_name: HashMap<String, usize>,
    pub imports: HashMap<String, (String, String)>,
    pub namespaces: HashMap<String, String>,
    pub exports: HashMap<String, Export>,
    pub stars: Vec<String>,
    pub extends: HashMap<String, String>,
    pub classes: HashSet<String>,
    pub damaged: bool,
}

/// Read a file. `None` when it is not JavaScript or TypeScript or could not be walked safely.
pub(super) fn read(path: &str, source: &str) -> Option<FileFacts> {
    let tree = parse_path(path, source)?;
    let root = tree.root_node();
    let mut facts = FileFacts {
        use_client: has_directive(root, source, "use client"),
        use_server: has_directive(root, source, "use server"),
        damaged: root.has_error(),
        ..FileFacts::default()
    };
    for (local, b) in import_bindings(&tree, source) {
        if !b.type_only {
            facts.imports.insert(local, (b.specifier, b.origin));
        }
    }
    facts.namespaces = namespace_imports(&tree, source).into_iter().collect();
    for statement in named_children(root) {
        if statement.kind() == "export_statement" {
            read_export(statement, source, &mut facts);
        } else {
            read_definition(statement, source, &mut facts);
        }
    }
    // Server actions written inside another function.
    for node in descendants(root) {
        if is_function_like(node) && is_inline_action(node, source) {
            let name = function_name(node, source)
                .map_or_else(|| format!("action:{}", line(node)), str::to_string);
            if !facts.by_name.contains_key(&name) {
                add(&mut facts, &name, node, source);
            }
        }
    }
    Some(facts)
}

fn has_directive(body: Node<'_>, source: &str, directive: &str) -> bool {
    named_children(body)
        .into_iter()
        .take_while(|c| {
            c.kind() == "expression_statement"
                && c.named_child(0).is_some_and(|s| s.kind() == "string")
        })
        .any(|c| {
            c.named_child(0)
                .is_some_and(|s| unquote(text(s, source)) == directive)
        })
}

pub(super) fn is_inline_action(node: Node<'_>, source: &str) -> bool {
    node.child_by_field_name("body")
        .is_some_and(|b| b.kind() == "statement_block" && has_directive(b, source, "use server"))
}

fn add(facts: &mut FileFacts, name: &str, node: Node<'_>, source: &str) {
    let func = build(name, node, source);
    facts.by_name.insert(name.to_string(), facts.funcs.len());
    facts.funcs.push(func);
    add_members(facts, name, node, source);
}

/// The functions an object or a factory offers: `service.list`, or `list` of the object that
/// `createService()` returns.
fn add_members(facts: &mut FileFacts, owner: &str, node: Node<'_>, source: &str) {
    for object in offered_objects(node) {
        for child in named_children(object) {
            let (key, value) = match child.kind() {
                "method_definition" => (child.child_by_field_name("name"), Some(child)),
                "pair" => (
                    child.child_by_field_name("key"),
                    child.child_by_field_name("value").map(strip),
                ),
                "shorthand_property_identifier" => {
                    let wanted = text(child, source);
                    let inner = descendants(node).into_iter().find(|n| {
                        is_function_like(*n)
                            && n.id() != node.id()
                            && function_name(*n, source) == Some(wanted)
                    });
                    (Some(child), inner)
                }
                _ => (None, None),
            };
            let (Some(key), Some(value)) = (key, value) else {
                continue;
            };
            if !is_function_like(value) && value.kind() != "call_expression" {
                continue;
            }
            let full = format!("{owner}.{}", unquote(text(key, source)));
            if !facts.by_name.contains_key(&full) {
                let func = build(&full, value, source);
                facts.by_name.insert(full, facts.funcs.len());
                facts.funcs.push(func);
            }
        }
    }
}

/// The object literals whose members are offered to the outside: the initializer itself, or what
/// the function returns.
pub(super) fn offered_objects(node: Node<'_>) -> Vec<Node<'_>> {
    let node = strip(node);
    if node.kind() == "object" {
        return vec![node];
    }
    if !is_function_like(node) {
        return Vec::new();
    }
    let Some(body) = node.child_by_field_name("body") else {
        return Vec::new();
    };
    let body = strip(body);
    if body.kind() == "object" {
        return vec![body];
    }
    named_children(body)
        .into_iter()
        .filter(|s| s.kind() == "return_statement")
        .filter_map(|s| s.named_child(0))
        .map(strip)
        .filter(|o| o.kind() == "object")
        .collect()
}

/// Peel what does not change a value: `await x`, `(x)`, `x as T`, `x!`, `x satisfies T`.
pub(super) fn strip(mut node: Node<'_>) -> Node<'_> {
    while matches!(
        node.kind(),
        "await_expression"
            | "parenthesized_expression"
            | "as_expression"
            | "non_null_expression"
            | "satisfies_expression"
            | "type_assertion"
    ) {
        let children = named_children(node);
        let next = if node.kind() == "type_assertion" {
            children.last()
        } else {
            children.first()
        };
        match next {
            Some(n) => node = *n,
            None => break,
        }
    }
    node
}

fn read_export(statement: Node<'_>, source: &str, facts: &mut FileFacts) {
    let from = statement
        .child_by_field_name("source")
        .map(|s| unquote(text(s, source)).to_string());
    if let Some(declaration) = statement.child_by_field_name("declaration") {
        let names = read_definition(declaration, source, facts);
        let is_default = has_token(statement, "default");
        for name in names {
            let exported = if is_default { "default" } else { &name };
            facts
                .exports
                .insert(exported.to_string(), Export::Local(name.clone()));
        }
        return;
    }
    if let Some(value) = statement.child_by_field_name("value") {
        let value = strip(value);
        if value.kind() == "identifier" {
            facts.exports.insert(
                "default".to_string(),
                Export::Local(text(value, source).to_string()),
            );
        } else {
            add(facts, "default", value, source);
            facts
                .exports
                .insert("default".to_string(), Export::Local("default".to_string()));
        }
        return;
    }
    let mut star = true;
    for child in named_children(statement) {
        if child.kind() == "namespace_export" {
            star = false;
        }
        if child.kind() != "export_clause" {
            continue;
        }
        star = false;
        for spec in named_children(child) {
            let Some(name) = spec.child_by_field_name("name") else {
                continue;
            };
            let origin = unquote(text(name, source)).to_string();
            let exported = spec
                .child_by_field_name("alias")
                .map_or_else(|| origin.clone(), |a| unquote(text(a, source)).to_string());
            let target = match &from {
                Some(specifier) => Export::From {
                    specifier: specifier.clone(),
                    origin,
                },
                None => Export::Local(origin),
            };
            facts.exports.insert(exported, target);
        }
    }
    if let (true, Some(specifier)) = (star, from) {
        facts.stars.push(specifier);
    }
}

fn has_token(node: Node<'_>, token: &str) -> bool {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(|c| c.kind() == token);
    found
}

/// Read a top level declaration and return the names it defines.
fn read_definition(node: Node<'_>, source: &str, facts: &mut FileFacts) -> Vec<String> {
    match node.kind() {
        "function_declaration" | "generator_function_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map_or("default", |n| text(n, source))
                .to_string();
            add(facts, &name, node, source);
            vec![name]
        }
        "class_declaration" | "abstract_class_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map_or("default", |n| text(n, source))
                .to_string();
            read_class(node, &name, source, facts);
            vec![name]
        }
        "lexical_declaration" | "variable_declaration" => {
            let mut names = Vec::new();
            for d in named_children(node) {
                let (Some(target), Some(value)) = (
                    d.child_by_field_name("name"),
                    d.child_by_field_name("value"),
                ) else {
                    continue;
                };
                for name in bound_names(target, source) {
                    add(facts, &name, strip(value), source);
                    names.push(name);
                }
            }
            names
        }
        _ => Vec::new(),
    }
}

fn read_class(node: Node<'_>, name: &str, source: &str, facts: &mut FileFacts) {
    facts.classes.insert(name.to_string());
    for h in named_children(node) {
        if h.kind() == "class_heritage" {
            if let Some(base) = descendants(h)
                .into_iter()
                .find(|n| n.kind() == "identifier")
            {
                facts
                    .extends
                    .insert(name.to_string(), text(base, source).to_string());
            }
        }
    }
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    for member in named_children(body) {
        let (key, value) = match member.kind() {
            "method_definition" => (member.child_by_field_name("name"), Some(member)),
            "public_field_definition" | "field_definition" => (
                member
                    .child_by_field_name("name")
                    .or_else(|| member.child_by_field_name("property")),
                member.child_by_field_name("value").map(strip),
            ),
            _ => (None, None),
        };
        if let (Some(key), Some(value)) = (key, value) {
            let full = format!("{name}.{}", text(key, source));
            let func = build(&full, value, source);
            facts.by_name.insert(full, facts.funcs.len());
            facts.funcs.push(func);
        }
    }
}

/// Every name a declaration target binds.
pub(super) fn bound_names(target: Node<'_>, source: &str) -> Vec<String> {
    if target.kind() == "identifier" {
        return vec![text(target, source).to_string()];
    }
    descendants(target)
        .into_iter()
        .filter(|n| {
            n.kind() == "shorthand_property_identifier_pattern"
                || (n.kind() == "identifier" && crate::extract::ecma_walk::is_binding_position(*n))
        })
        .map(|n| text(n, source).to_string())
        .collect()
}
