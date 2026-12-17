//! Python: the writes that can change a module-level name, so a name written more than once is
//! never read as a constant. A write of the name itself (anywhere at module scope, or through
//! `global` in a function) and a write into its keys or attributes (`SETTINGS["k"] = ...`,
//! `Config.MODEL = ...`, `SETTINGS.update(...)`) both count.

use std::collections::HashMap;

use tree_sitter::Node;

use super::python_values::{plain_string, unwrap};
use crate::extract::ecma_walk::{named_children, text};

/// A write into `base` at `keys` (`None`: a key the code computes, which can be any key).
pub(super) struct MemberWrite<'t> {
    pub(super) base: Node<'t>,
    pub(super) keys: Vec<Option<String>>,
}

/// Every write of a name in `scope` (the module, or a function body), without entering the
/// functions, classes and lambdas inside it, which are scopes of their own.
pub(super) fn record_writes<'t>(
    scope: Node<'t>,
    source: &str,
    into: &mut HashMap<String, Vec<Node<'t>>>,
) {
    for child in named_children(scope) {
        match child.kind() {
            "function_definition" | "class_definition" => {
                if let Some(name) = child.child_by_field_name("name") {
                    push_write(into, name, child, source);
                }
                continue;
            }
            "lambda" => continue,
            "assignment" => {
                if let Some(left) = child.child_by_field_name("left") {
                    if left.kind() == "identifier" {
                        // An annotation with no value counts as a write too.
                        let value = child.child_by_field_name("right").unwrap_or(child);
                        push_write(into, left, value, source);
                    } else {
                        for name in target_names(left) {
                            push_write(into, name, child, source);
                        }
                    }
                }
            }
            "augmented_assignment" | "for_statement" => {
                if let Some(left) = child.child_by_field_name("left") {
                    for name in target_names(left) {
                        push_write(into, name, child, source);
                    }
                }
            }
            "named_expression" => {
                if let Some(name) = child.child_by_field_name("name") {
                    let value = child.child_by_field_name("value").unwrap_or(child);
                    push_write(into, name, value, source);
                }
            }
            "aliased_import" => {}
            _ => {
                // `with ... as NAME`, `except ... as NAME`, `case ... as NAME`.
                if let Some(alias) = child.child_by_field_name("alias") {
                    for name in target_names(alias) {
                        push_write(into, name, child, source);
                    }
                }
            }
        }
        record_writes(child, source, into);
    }
}

fn push_write<'t>(
    into: &mut HashMap<String, Vec<Node<'t>>>,
    name: Node<'_>,
    value: Node<'t>,
    source: &str,
) {
    into.entry(text(name, source).to_string())
        .or_default()
        .push(value);
}

/// The names a target binds: `NAME`, `A, B`, `(A, [B, *C])`. An attribute or a subscript target
/// binds no name (it is a [`MemberWrite`]).
fn target_names(target: Node<'_>) -> Vec<Node<'_>> {
    match target.kind() {
        "identifier" => vec![target],
        "attribute" | "subscript" => Vec::new(),
        _ => named_children(target)
            .into_iter()
            .flat_map(target_names)
            .collect(),
    }
}

/// The names a function declares `global`, outside the functions nested in it.
pub(super) fn declared_global(body: Node<'_>, source: &str) -> Vec<String> {
    declared(body, "global_statement", source)
}

/// The names a function declares `nonlocal`, outside the functions nested in it.
pub(super) fn declared_nonlocal(body: Node<'_>, source: &str) -> Vec<String> {
    declared(body, "nonlocal_statement", source)
}

fn declared(body: Node<'_>, statement: &str, source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for child in named_children(body) {
        match child.kind() {
            "function_definition" | "class_definition" | "lambda" => {}
            kind if kind == statement => out.extend(
                named_children(child)
                    .into_iter()
                    .filter(|n| n.kind() == "identifier")
                    .map(|n| text(n, source).to_string()),
            ),
            _ => out.extend(declared(child, statement, source)),
        }
    }
    out
}

/// Whether `function` (a `def` or a `lambda`) has a parameter called `name`.
pub(super) fn has_parameter(function: Node<'_>, name: &str, source: &str) -> bool {
    let Some(params) = function.child_by_field_name("parameters") else {
        return false;
    };
    named_children(params).into_iter().any(|p| {
        let id = match p.kind() {
            "identifier" => Some(p),
            "default_parameter" | "typed_default_parameter" => p.child_by_field_name("name"),
            "typed_parameter" | "list_splat_pattern" | "dictionary_splat_pattern" => {
                named_children(p)
                    .into_iter()
                    .find(|c| c.kind() == "identifier")
            }
            _ => None,
        };
        id.is_some_and(|id| text(id, source) == name)
    })
}

/// Whether the function `function` binds `name` itself: a parameter, an import, or a write of
/// the name in its body outside the functions and classes nested in it.
pub(super) fn binds_name(function: Node<'_>, name: &str, source: &str) -> bool {
    if has_parameter(function, name, source) {
        return true;
    }
    let Some(body) = function.child_by_field_name("body") else {
        return false;
    };
    if imports_name(body, name, source) {
        return true;
    }
    let mut writes = HashMap::new();
    record_writes(body, source, &mut writes);
    writes.contains_key(name)
}

/// Whether `scope` imports `name` (an `import` or a `from ... import`) outside the functions,
/// classes and lambdas nested in it. An import binds a local name in Python.
fn imports_name(scope: Node<'_>, name: &str, source: &str) -> bool {
    for child in named_children(scope) {
        match child.kind() {
            "function_definition" | "class_definition" | "lambda" => continue,
            "import_statement" => {
                for item in named_children(child) {
                    match item.kind() {
                        "dotted_name" => {
                            let full = text(item, source);
                            if full.split('.').next() == Some(name) {
                                return true;
                            }
                        }
                        "aliased_import" => {
                            if item
                                .child_by_field_name("alias")
                                .is_some_and(|a| text(a, source) == name)
                            {
                                return true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            "import_from_statement" => {
                let mut cursor = child.walk();
                for item in child.children_by_field_name("name", &mut cursor) {
                    match item.kind() {
                        "dotted_name" => {
                            if text(item, source) == name {
                                return true;
                            }
                        }
                        "aliased_import" => {
                            if item
                                .child_by_field_name("alias")
                                .is_some_and(|a| text(a, source) == name)
                            {
                                return true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {
                if imports_name(child, name, source) {
                    return true;
                }
            }
        }
    }
    false
}

/// The methods of a dict that change its entries.
const DICT_WRITERS: &[&str] = &["update", "setdefault", "pop", "popitem", "clear"];

/// The writes into a name's keys or attributes at `node`: an assignment or `del` whose target is
/// `BASE...[key]` or `BASE....attr`, a dict method that changes entries, and `setattr` or
/// `delattr`.
pub(super) fn record_member_writes<'t>(
    node: Node<'t>,
    source: &str,
    into: &mut Vec<MemberWrite<'t>>,
) {
    let mut targets: Vec<Node<'t>> = Vec::new();
    match node.kind() {
        "assignment" | "augmented_assignment" => {
            if let Some(left) = node.child_by_field_name("left") {
                targets.extend(member_targets(left));
            }
        }
        "delete_statement" => {
            for child in named_children(node) {
                targets.extend(member_targets(child));
            }
        }
        "call" => {
            let Some(callee) = node.child_by_field_name("function") else {
                return;
            };
            let first_arg = node
                .child_by_field_name("arguments")
                .and_then(|a| named_children(a).into_iter().next());
            match callee.kind() {
                "attribute" => {
                    let changes = callee
                        .child_by_field_name("attribute")
                        .is_some_and(|a| DICT_WRITERS.contains(&text(a, source)));
                    if let (true, Some(object)) = (changes, callee.child_by_field_name("object")) {
                        if let Some((base, mut keys)) = member_path(object, source) {
                            keys.push(None);
                            into.push(MemberWrite { base, keys });
                        }
                    }
                }
                "identifier" if matches!(text(callee, source), "setattr" | "delattr") => {
                    if let Some((base, mut keys)) = first_arg.and_then(|a| member_path(a, source)) {
                        keys.push(None);
                        into.push(MemberWrite { base, keys });
                    }
                }
                _ => {}
            }
            return;
        }
        _ => return,
    }
    for target in targets {
        if let Some((base, keys)) = member_path(target, source) {
            into.push(MemberWrite { base, keys });
        }
    }
}

/// The attribute and subscript targets in an assignment's left side.
fn member_targets(target: Node<'_>) -> Vec<Node<'_>> {
    match target.kind() {
        "attribute" | "subscript" => vec![target],
        "identifier" => Vec::new(),
        _ => named_children(target)
            .into_iter()
            .flat_map(member_targets)
            .collect(),
    }
}

/// `BASE["a"].b` as its base name and its keys, outermost first; a subscript the code computes
/// is `None`.
fn member_path<'t>(node: Node<'t>, source: &str) -> Option<(Node<'t>, Vec<Option<String>>)> {
    let mut keys = Vec::new();
    let mut current = unwrap(node);
    loop {
        match current.kind() {
            "attribute" => {
                keys.push(Some(
                    text(current.child_by_field_name("attribute")?, source).to_string(),
                ));
                current = unwrap(current.child_by_field_name("object")?);
            }
            "subscript" => {
                keys.push(plain_string(
                    current.child_by_field_name("subscript")?,
                    source,
                ));
                current = unwrap(current.child_by_field_name("value")?);
            }
            "identifier" => break,
            _ => return None,
        }
    }
    keys.reverse();
    Some((current, keys))
}
