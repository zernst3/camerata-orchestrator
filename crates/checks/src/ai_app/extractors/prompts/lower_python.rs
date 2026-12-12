//! Python lowered into the [`super::form`].

use std::collections::HashMap;

use tree_sitter::{Node, Tree};

use super::form::{Arg, Binding, Expr, FileForm, Function, Lines, Member, Param};
use super::lower::{
    field_write, hoist_outer_writes, lines, mutation, push_function, MAX_DEPTH, MUTATING_METHODS,
};
use crate::extract::ecma_walk::{descendants, named_children, text};

/// The decorator methods that make a function a web route (Flask, FastAPI, Starlette, Django
/// Ninja and similar): `@app.post("/x")`, `@router.get(...)`, `@bp.route(...)`.
const ROUTE_DECORATORS: &[&str] = &[
    "route",
    "get",
    "post",
    "put",
    "patch",
    "delete",
    "api_route",
    "websocket",
];

/// The file's form, and the function index of every function node by node id.
pub(crate) fn file(tree: &Tree, source: &str) -> (FileForm, HashMap<usize, usize>) {
    let root = tree.root_node();
    let mut form = FileForm::default();
    let nodes = descendants(root);
    let mut index: HashMap<usize, usize> = HashMap::new();
    for node in &nodes {
        if is_function(*node) {
            let function = Function {
                name: node
                    .child_by_field_name("name")
                    .map(|n| text(n, source).to_string()),
                params: params(*node, source),
                route: is_route(*node, source),
                ..Function::default()
            };
            index.insert(node.id(), push_function(&mut form, function));
        }
        imports(*node, source, &mut form.imports);
    }
    for node in &nodes {
        if matches!(node.kind(), "global_statement" | "nonlocal_statement") {
            if let Some(f) = enclosing(*node, &index) {
                for name in named_children(*node) {
                    if name.kind() == "identifier" {
                        form.functions[f]
                            .outer_names
                            .insert(text(name, source).to_string());
                    }
                }
            }
        }
    }
    for node in &nodes {
        if is_function(*node) {
            let me = index[&node.id()];
            form.functions[me].parent = enclosing(*node, &index);
            form.functions[me].returns = returns(*node, source);
        }
        for (name, binding) in bindings(*node, source) {
            let target = match enclosing(*node, &index) {
                Some(f) => &mut form.functions[f].bindings,
                None => &mut form.module,
            };
            target.entry(name).or_default().push(binding);
        }
    }
    hoist_outer_writes(&mut form);
    (form, index)
}

fn is_function(node: Node<'_>) -> bool {
    matches!(node.kind(), "function_definition" | "lambda")
}

/// The innermost function around `node`, not counting `node` itself.
pub(crate) fn enclosing(node: Node<'_>, index: &HashMap<usize, usize>) -> Option<usize> {
    let mut current = node.parent();
    while let Some(n) = current {
        if let Some(f) = index.get(&n.id()) {
            return Some(*f);
        }
        current = n.parent();
    }
    None
}

/// Whether a node is a call.
pub(crate) fn is_call(node: Node<'_>) -> bool {
    node.kind() == "call"
}

/// Whether a function is decorated as a web route.
fn is_route(function: Node<'_>, source: &str) -> bool {
    let Some(decorated) = function
        .parent()
        .filter(|p| p.kind() == "decorated_definition")
    else {
        return false;
    };
    named_children(decorated)
        .into_iter()
        .filter(|d| d.kind() == "decorator")
        .any(|d| {
            let written = text(d, source);
            let callee = written
                .trim_start_matches('@')
                .split('(')
                .next()
                .unwrap_or_default();
            let last = callee.rsplit('.').next().unwrap_or_default().trim();
            callee.contains('.') && ROUTE_DECORATORS.contains(&last)
        })
}

/// The names an import binds, with their module.
fn imports(node: Node<'_>, source: &str, out: &mut std::collections::BTreeMap<String, String>) {
    match node.kind() {
        "import_statement" => {
            for name in named_children(node) {
                let (module, local) = aliased(name, source);
                let local = local.split('.').next().unwrap_or_default().to_string();
                out.insert(local, module);
            }
        }
        "import_from_statement" => {
            let module = node
                .child_by_field_name("module_name")
                .map(|m| text(m, source).to_string())
                .unwrap_or_default();
            let mut cursor = node.walk();
            for name in node.children_by_field_name("name", &mut cursor) {
                let (_, local) = aliased(name, source);
                out.insert(local, module.clone());
            }
        }
        _ => {}
    }
}

/// `a.b as c` gives (`a.b`, `c`); `a.b` gives (`a.b`, `a.b`).
fn aliased(node: Node<'_>, source: &str) -> (String, String) {
    if node.kind() == "aliased_import" {
        let name = node
            .child_by_field_name("name")
            .map(|n| text(n, source).to_string())
            .unwrap_or_default();
        let alias = node
            .child_by_field_name("alias")
            .map(|n| text(n, source).to_string())
            .unwrap_or_else(|| name.clone());
        return (name, alias);
    }
    let written = text(node, source).to_string();
    (written.clone(), written)
}

/// The parameters of a function node.
fn params(function: Node<'_>, source: &str) -> Vec<Param> {
    let Some(list) = function.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for param in named_children(list) {
        let (name, annotation, default) = match param.kind() {
            "identifier" => (Some(param), None, None),
            "typed_parameter" => (
                named_children(param)
                    .into_iter()
                    .find(|c| c.kind() == "identifier"),
                param.child_by_field_name("type"),
                None,
            ),
            "default_parameter" | "typed_default_parameter" => (
                param.child_by_field_name("name"),
                param.child_by_field_name("type"),
                param.child_by_field_name("value"),
            ),
            _ => (None, None, None),
        };
        let Some(name) = name else { continue };
        let name = text(name, source).to_string();
        if name == "self" || name == "cls" {
            continue;
        }
        let injected = default.is_some_and(|d| {
            d.kind() == "call"
                && d.child_by_field_name("function")
                    .is_some_and(|f| text(f, source).ends_with("Depends"))
        });
        out.push(Param {
            name,
            annotation: annotation.map(|a| text(a, source).to_string()),
            injected,
            path: Vec::new(),
        });
    }
    out
}

/// What a node assigns, a write through a field (`messages[1]["content"] = q`) or a call that
/// adds to a list or dict (`messages.append(m)`).
fn bindings(node: Node<'_>, source: &str) -> Vec<(String, Binding)> {
    if node.kind() == "call" {
        // Only a call of a listed method is lowered here, so the walk over every call stays
        // linear.
        let adds = node
            .child_by_field_name("function")
            .filter(|f| f.kind() == "attribute")
            .and_then(|f| f.child_by_field_name("attribute"))
            .is_some_and(|a| MUTATING_METHODS.contains(&text(a, source)));
        return if adds {
            mutation(&expr(node, source)).into_iter().collect()
        } else {
            Vec::new()
        };
    }
    let (target, value, item, declares) = match node.kind() {
        "assignment" => (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
            false,
            true,
        ),
        "augmented_assignment" => (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
            false,
            false,
        ),
        "named_expression" => (
            node.child_by_field_name("name"),
            node.child_by_field_name("value"),
            false,
            true,
        ),
        "for_statement" | "for_in_clause" => (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
            true,
            true,
        ),
        "as_pattern" => {
            let value = named_children(node).into_iter().next();
            let target = node
                .child_by_field_name("alias")
                .and_then(|a| named_children(a).into_iter().next().or(Some(a)));
            (target, value, false, true)
        }
        _ => return Vec::new(),
    };
    let (Some(target), Some(value)) = (target, value) else {
        return Vec::new();
    };
    let value = expr(value, source);
    if matches!(target.kind(), "attribute" | "subscript") {
        return field_write(&expr(target, source), value)
            .into_iter()
            .collect();
    }
    let mut out = Vec::new();
    let start = if item { vec![None] } else { Vec::new() };
    target_names(target, source, start, &mut out);
    out.into_iter()
        .map(|(name, path)| {
            (
                name,
                Binding {
                    value: value.clone(),
                    path,
                    declares,
                },
            )
        })
        .collect()
}

fn target_names(
    target: Node<'_>,
    source: &str,
    path: Vec<Option<String>>,
    out: &mut Vec<(String, Vec<Option<String>>)>,
) {
    match target.kind() {
        "identifier" => out.push((text(target, source).to_string(), path)),
        "pattern_list" | "tuple_pattern" | "list_pattern" | "tuple" | "list" => {
            for item in named_children(target) {
                let mut next = path.clone();
                next.push(None);
                target_names(item, source, next, out);
            }
        }
        _ => {}
    }
}

/// What a function returns.
fn returns(function: Node<'_>, source: &str) -> Vec<Expr> {
    let Some(body) = function.child_by_field_name("body") else {
        return Vec::new();
    };
    if function.kind() == "lambda" {
        return vec![expr(body, source)];
    }
    let mut out = Vec::new();
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        if n.kind() == "return_statement" {
            if let Some(value) = named_children(n).into_iter().next() {
                out.push(expr(value, source));
            }
            continue;
        }
        for child in named_children(n) {
            if !is_function(child) && child.kind() != "class_definition" {
                stack.push(child);
            }
        }
    }
    out
}

/// A node as an expression.
pub(crate) fn expr(node: Node<'_>, source: &str) -> Expr {
    lower(node, source, 0)
}

fn lower(node: Node<'_>, source: &str, depth: usize) -> Expr {
    let at = lines(node);
    if depth > MAX_DEPTH {
        return Expr::Deep { at };
    }
    let sub = |n: Node<'_>| lower(n, source, depth + 1);
    let field = |name: &str| node.child_by_field_name(name);
    match node.kind() {
        "string" => string(node, source, depth),
        "concatenated_string" => {
            let parts: Vec<Expr> = named_children(node).into_iter().map(sub).collect();
            join_strings(parts, at)
        }
        "integer" | "float" | "true" | "false" | "none" | "ellipsis" => Expr::Scalar { at },
        "identifier" => Expr::Name {
            name: text(node, source).to_string(),
            at,
        },
        "attribute" => match (field("object"), field("attribute")) {
            (Some(object), Some(attribute)) => Expr::Member {
                base: Box::new(sub(object)),
                field: Some(text(attribute, source).to_string()),
                at,
            },
            _ => other(node, source, depth),
        },
        "subscript" => match field("value") {
            Some(value) => Expr::Member {
                base: Box::new(sub(value)),
                field: field("subscript")
                    .filter(|s| s.kind() == "string")
                    .and_then(|s| match string(s, source, depth + 1) {
                        Expr::Text { value, .. } => Some(value),
                        _ => None,
                    }),
                at,
            },
            None => other(node, source, depth),
        },
        "call" => match field("function") {
            Some(callee) => Expr::Call {
                callee: Box::new(sub(callee)),
                args: field("arguments")
                    .map(|list| arguments(list, source, depth))
                    .unwrap_or_default(),
                at,
            },
            None => other(node, source, depth),
        },
        "await" | "parenthesized_expression" => named_children(node)
            .into_iter()
            .next()
            .map(sub)
            .unwrap_or(Expr::Other {
                parts: Vec::new(),
                at,
            }),
        "binary_operator" => match (field("left"), field("right")) {
            (Some(left), Some(right)) => Expr::Binary {
                op: field("operator")
                    .map(|o| text(o, source).to_string())
                    .unwrap_or_default(),
                left: Box::new(sub(left)),
                right: Box::new(sub(right)),
                at,
            },
            _ => other(node, source, depth),
        },
        "conditional_expression" => {
            let children = named_children(node);
            Expr::Other {
                parts: [children.first(), children.get(2)]
                    .into_iter()
                    .flatten()
                    .map(|c| sub(*c))
                    .collect(),
                at,
            }
        }
        "list" | "tuple" | "set" | "expression_list" => Expr::Array {
            items: named_children(node).into_iter().map(sub).collect(),
            at,
        },
        "dictionary" => Expr::Object {
            members: named_children(node)
                .into_iter()
                .filter_map(|m| match m.kind() {
                    "pair" => Some(Member {
                        key: m.child_by_field_name("key").and_then(|k| {
                            match string(k, source, depth + 1) {
                                Expr::Text { value, .. } if k.kind() == "string" => Some(value),
                                _ => None,
                            }
                        }),
                        value: m
                            .child_by_field_name("value")
                            .map(sub)
                            .unwrap_or(Expr::Deep { at }),
                    }),
                    "dictionary_splat" => Some(Member {
                        key: None,
                        value: sub(m),
                    }),
                    _ => None,
                })
                .collect(),
            at,
        },
        "list_splat" | "dictionary_splat" => Expr::Spread {
            value: Box::new(
                named_children(node)
                    .into_iter()
                    .next()
                    .map(sub)
                    .unwrap_or(Expr::Deep { at }),
            ),
            at,
        },
        "lambda" => Expr::Lambda { at },
        _ => other(node, source, depth),
    }
}

fn other(node: Node<'_>, source: &str, depth: usize) -> Expr {
    Expr::Other {
        parts: named_children(node)
            .into_iter()
            .map(|c| lower(c, source, depth + 1))
            .collect(),
        at: lines(node),
    }
}

fn arguments(list: Node<'_>, source: &str, depth: usize) -> Vec<Arg> {
    named_children(list)
        .into_iter()
        .map(|a| match a.kind() {
            "keyword_argument" => Arg {
                key: a
                    .child_by_field_name("name")
                    .map(|n| text(n, source).to_string()),
                value: a
                    .child_by_field_name("value")
                    .map(|v| lower(v, source, depth + 1))
                    .unwrap_or(Expr::Deep { at: lines(a) }),
            },
            _ => Arg {
                key: None,
                value: lower(a, source, depth + 1),
            },
        })
        .collect()
}

/// A string literal: plain text, or a template when it interpolates (an f-string).
fn string(node: Node<'_>, source: &str, depth: usize) -> Expr {
    let at = lines(node);
    let children = named_children(node);
    let parts: Vec<Expr> = children
        .iter()
        .filter(|c| c.kind() == "interpolation")
        .filter_map(|c| c.child_by_field_name("expression"))
        .map(|c| lower(c, source, depth + 1))
        .collect();
    let fixed: String = children
        .iter()
        .filter(|c| matches!(c.kind(), "string_content" | "escape_sequence"))
        .map(|c| text(*c, source))
        .collect();
    if parts.is_empty() {
        Expr::Text { value: fixed, at }
    } else {
        Expr::Template {
            chars: fixed.chars().count(),
            parts,
            at,
        }
    }
}

/// Adjacent string literals as one.
fn join_strings(parts: Vec<Expr>, at: Lines) -> Expr {
    let mut value = String::new();
    let mut chars = 0usize;
    let mut subs = Vec::new();
    let mut plain = true;
    for part in parts {
        match part {
            Expr::Text { value: v, .. } => {
                chars += v.chars().count();
                value.push_str(&v);
            }
            Expr::Template {
                chars: c, parts: p, ..
            } => {
                plain = false;
                chars += c;
                subs.extend(p);
            }
            other => {
                plain = false;
                subs.push(other);
            }
        }
    }
    if plain {
        Expr::Text { value, at }
    } else {
        Expr::Template {
            chars,
            parts: subs,
            at,
        }
    }
}
