//! JavaScript and TypeScript lowered into the [`super::form`].

use std::collections::HashMap;

use tree_sitter::{Node, Tree};

use super::form::{Arg, Binding, Expr, FileForm, Function, Member, Param};
use super::lower::{
    field_write, hoist_outer_writes, lines, mutation, push_function, MAX_DEPTH, MUTATING_METHODS,
};
use crate::extract::ecma_walk::{
    descendants, function_name, import_bindings, is_function_like, named_children,
    namespace_imports, text, unquote,
};

/// The file's form, and the function index of every function node by node id.
pub(crate) fn file(tree: &Tree, source: &str) -> (FileForm, HashMap<usize, usize>) {
    let root = tree.root_node();
    let mut form = FileForm::default();
    for (local, binding) in import_bindings(tree, source) {
        form.imports.insert(local, binding.specifier);
    }
    for (local, specifier) in namespace_imports(tree, source) {
        form.imports.insert(local, specifier);
    }
    let nodes = descendants(root);
    let mut index: HashMap<usize, usize> = HashMap::new();
    for node in &nodes {
        if is_function_like(*node) {
            let function = Function {
                name: function_name(*node, source).map(str::to_string),
                params: params(*node, source),
                ..Function::default()
            };
            index.insert(node.id(), push_function(&mut form, function));
        }
    }
    for node in &nodes {
        if is_function_like(*node) {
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

/// Whether a node is a call or a construction.
pub(crate) fn is_call(node: Node<'_>) -> bool {
    matches!(node.kind(), "call_expression" | "new_expression")
}

/// The parameters of a function node.
fn params(function: Node<'_>, source: &str) -> Vec<Param> {
    let mut out = Vec::new();
    if let Some(single) = function.child_by_field_name("parameter") {
        pattern_params(single, source, &mut out);
        return out;
    }
    let Some(list) = function.child_by_field_name("parameters") else {
        return out;
    };
    for param in named_children(list) {
        let pattern = match param.kind() {
            "required_parameter" | "optional_parameter" => {
                param.child_by_field_name("pattern").unwrap_or(param)
            }
            _ => param,
        };
        let annotation = param
            .child_by_field_name("type")
            .map(|t| text(t, source).trim_start_matches(':').trim().to_string());
        let before = out.len();
        pattern_params(pattern, source, &mut out);
        for p in &mut out[before..] {
            p.annotation = annotation.clone();
        }
    }
    out
}

/// The names a parameter pattern binds.
fn pattern_params(pattern: Node<'_>, source: &str, out: &mut Vec<Param>) {
    let mut names = Vec::new();
    pattern_names(pattern, source, Vec::new(), &mut names);
    out.extend(names.into_iter().map(|(name, path)| Param {
        name,
        annotation: None,
        injected: false,
        path,
    }));
}

/// The names a binding pattern binds, each with the fields it takes out of the value.
fn pattern_names(
    pattern: Node<'_>,
    source: &str,
    path: Vec<Option<String>>,
    out: &mut Vec<(String, Vec<Option<String>>)>,
) {
    match pattern.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => {
            let name = text(pattern, source).to_string();
            let mut full = path;
            if pattern.kind() == "shorthand_property_identifier_pattern" {
                full.push(Some(name.clone()));
            }
            out.push((name, full));
        }
        "object_pattern" => {
            for member in named_children(pattern) {
                match member.kind() {
                    "shorthand_property_identifier_pattern" => {
                        pattern_names(member, source, path.clone(), out)
                    }
                    "pair_pattern" => {
                        let key = member
                            .child_by_field_name("key")
                            .map(|k| unquote(text(k, source)).to_string());
                        if let Some(value) = member.child_by_field_name("value") {
                            let mut next = path.clone();
                            next.push(key);
                            pattern_names(value, source, next, out);
                        }
                    }
                    "object_assignment_pattern" => {
                        if let Some(left) = member.child_by_field_name("left") {
                            pattern_names(left, source, path.clone(), out);
                        }
                    }
                    "rest_pattern" => {
                        for inner in named_children(member) {
                            pattern_names(inner, source, path.clone(), out);
                        }
                    }
                    _ => {}
                }
            }
        }
        "array_pattern" => {
            for item in named_children(pattern) {
                let mut next = path.clone();
                next.push(None);
                pattern_names(item, source, next, out);
            }
        }
        "assignment_pattern" => {
            if let Some(left) = pattern.child_by_field_name("left") {
                pattern_names(left, source, path, out);
            }
        }
        "rest_pattern" => {
            for inner in named_children(pattern) {
                pattern_names(inner, source, path.clone(), out);
            }
        }
        _ => {}
    }
}

/// What a node assigns: a declaration, an assignment, a `for ... of` variable, a write through a
/// field (`messages[0].content = q`) or a call that adds to a list (`messages.push(m)`).
fn bindings(node: Node<'_>, source: &str) -> Vec<(String, Binding)> {
    if node.kind() == "call_expression" {
        // Only a call of a listed method is lowered here, so the walk over every call stays
        // linear.
        let adds = node
            .child_by_field_name("function")
            .filter(|f| f.kind() == "member_expression")
            .and_then(|f| f.child_by_field_name("property"))
            .is_some_and(|p| MUTATING_METHODS.contains(&text(p, source)));
        return if adds {
            mutation(&expr(node, source)).into_iter().collect()
        } else {
            Vec::new()
        };
    }
    let (target, value, item, declares) = match node.kind() {
        "variable_declarator" => (
            node.child_by_field_name("name"),
            node.child_by_field_name("value"),
            false,
            true,
        ),
        "assignment_expression" | "augmented_assignment_expression" => (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
            false,
            false,
        ),
        "for_in_statement" => (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
            true,
            node.child_by_field_name("kind").is_some(),
        ),
        _ => return Vec::new(),
    };
    let (Some(target), Some(value)) = (target, value) else {
        return Vec::new();
    };
    let value = expr(value, source);
    if matches!(target.kind(), "member_expression" | "subscript_expression") {
        return field_write(&expr(target, source), value)
            .into_iter()
            .collect();
    }
    let start = if item { vec![None] } else { Vec::new() };
    let mut names = Vec::new();
    pattern_names(target, source, start, &mut names);
    names
        .into_iter()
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

/// What a function returns: its `return` statements, or an arrow function's expression body.
fn returns(function: Node<'_>, source: &str) -> Vec<Expr> {
    let Some(body) = function.child_by_field_name("body") else {
        return Vec::new();
    };
    if body.kind() != "statement_block" {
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
            if !is_function_like(child) {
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
        "string" => Expr::Text {
            value: quoted(node, source),
            at,
        },
        "template_string" => template(node, source, depth),
        "number" | "true" | "false" | "null" | "undefined" | "regex" => Expr::Scalar { at },
        "identifier" | "shorthand_property_identifier" | "this" | "property_identifier" => {
            Expr::Name {
                name: text(node, source).to_string(),
                at,
            }
        }
        "meta_property" => Expr::Name {
            name: text(node, source).split_whitespace().collect(),
            at,
        },
        "member_expression" => match (field("object"), field("property")) {
            (Some(object), Some(property)) => Expr::Member {
                base: Box::new(sub(object)),
                field: Some(text(property, source).to_string()),
                at,
            },
            _ => other(node, source, depth),
        },
        "subscript_expression" => match field("object") {
            Some(object) => Expr::Member {
                base: Box::new(sub(object)),
                field: field("index")
                    .filter(|i| i.kind() == "string")
                    .map(|i| quoted(i, source)),
                at,
            },
            None => other(node, source, depth),
        },
        "call_expression" | "new_expression" => {
            let callee = field("function").or_else(|| field("constructor"));
            match callee {
                Some(callee) if callee.kind() != "import" => Expr::Call {
                    callee: Box::new(sub(callee)),
                    args: field("arguments")
                        .map(|list| {
                            named_children(list)
                                .into_iter()
                                .map(|a| Arg {
                                    key: None,
                                    value: sub(a),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    at,
                },
                _ => other(node, source, depth),
            }
        }
        "await_expression"
        | "parenthesized_expression"
        | "as_expression"
        | "satisfies_expression"
        | "non_null_expression"
        | "type_assertion" => named_children(node)
            .into_iter()
            .find(|c| !c.kind().contains("type"))
            .map(sub)
            .unwrap_or(Expr::Other {
                parts: Vec::new(),
                at,
            }),
        "binary_expression" => match (field("left"), field("right")) {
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
        "ternary_expression" => Expr::Other {
            parts: [field("consequence"), field("alternative")]
                .into_iter()
                .flatten()
                .map(sub)
                .collect(),
            at,
        },
        "array" => Expr::Array {
            items: named_children(node).into_iter().map(sub).collect(),
            at,
        },
        "object" => Expr::Object {
            members: named_children(node)
                .into_iter()
                .filter_map(|m| member(m, source, depth))
                .collect(),
            at,
        },
        "spread_element" => Expr::Spread {
            value: Box::new(
                named_children(node)
                    .into_iter()
                    .next()
                    .map(sub)
                    .unwrap_or(Expr::Deep { at }),
            ),
            at,
        },
        kind if is_function_like(node) || kind == "class" => Expr::Lambda { at },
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

/// One member of an object literal.
fn member(node: Node<'_>, source: &str, depth: usize) -> Option<Member> {
    let sub = |n: Node<'_>| lower(n, source, depth + 1);
    match node.kind() {
        "pair" => {
            let key = node.child_by_field_name("key")?;
            let value = node.child_by_field_name("value")?;
            let key = match key.kind() {
                "property_identifier" | "number" => Some(text(key, source).to_string()),
                "string" => Some(quoted(key, source)),
                _ => None,
            };
            Some(Member {
                key,
                value: sub(value),
            })
        }
        "shorthand_property_identifier" => Some(Member {
            key: Some(text(node, source).to_string()),
            value: sub(node),
        }),
        "spread_element" => Some(Member {
            key: None,
            value: sub(node),
        }),
        _ => None,
    }
}

/// A template literal: plain text when it has no substitution.
fn template(node: Node<'_>, source: &str, depth: usize) -> Expr {
    let at = lines(node);
    let children = named_children(node);
    let parts: Vec<Expr> = children
        .iter()
        .filter(|c| c.kind() == "template_substitution")
        .filter_map(|c| named_children(*c).into_iter().next())
        .map(|c| lower(c, source, depth + 1))
        .collect();
    let fixed: String = children
        .iter()
        .filter(|c| matches!(c.kind(), "string_fragment" | "escape_sequence"))
        .map(|c| text(*c, source))
        .collect();
    if parts.is_empty() {
        let raw = text(node, source);
        let value = raw
            .get(1..raw.len().saturating_sub(1))
            .unwrap_or_default()
            .to_string();
        return Expr::Text { value, at };
    }
    Expr::Template {
        chars: fixed.chars().count(),
        parts,
        at,
    }
}

/// The text between a string literal's quotes.
fn quoted(node: Node<'_>, source: &str) -> String {
    let raw = text(node, source);
    raw.get(1..raw.len().saturating_sub(1))
        .unwrap_or_default()
        .to_string()
}
