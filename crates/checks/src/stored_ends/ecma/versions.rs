//! A field that is read on one of two ways, where a condition on the same value picks the way:
//! `if (saved.v === 2) return saved.name; return saved.title;`. An older version of the app stored
//! the one field, the new one stores the other.

use std::collections::BTreeSet;

use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::stored_ends::form::Field;

/// Steps up from a field to the condition that picks it.
const MAX_UP: usize = 40;

/// Mark `found`, the read of a field at `node`, when it stands on one of two such ways.
pub(super) fn find(tree: &Syntax<'_>, node: NodeId, found: &mut Field) {
    let Some(value) = tree.child(node, "object").map(|object| tree.text(object)) else {
        return;
    };
    let mut way = node;
    for _ in 0..MAX_UP {
        let up = tree.parent(way);
        if up == way || is_function(tree.kind(up)) {
            return;
        }
        for (condition, others) in choices(tree, up, way) {
            let Some(is_of_versions) = asks(tree, condition, value) else {
                continue;
            };
            let read: BTreeSet<String> = others
                .into_iter()
                .flat_map(|other| fields_of(tree, other, value))
                .collect();
            if read.is_empty() {
                continue;
            }
            found.copes = true;
            if is_of_versions {
                found.beside.extend(read);
            }
        }
        way = up;
    }
}

/// The conditions at `up` that decide whether `way` is taken, each with what is done otherwise.
fn choices(tree: &Syntax<'_>, up: NodeId, way: NodeId) -> Vec<(NodeId, Vec<NodeId>)> {
    match tree.kind(up) {
        "if_statement" => {
            let part = |field| tree.child(up, field);
            let (Some(condition), Some(then)) = (part("condition"), part("consequence")) else {
                return Vec::new();
            };
            if way == condition {
                return Vec::new();
            }
            let others = match (way == then, part("alternative")) {
                (true, Some(other)) => vec![other],
                (true, None) => {
                    let mut after = tree.children(tree.parent(up));
                    after.by_ref().find(|one| *one == up);
                    after.collect()
                }
                (false, _) => vec![then],
            };
            vec![(condition, others)]
        }
        // What stands behind `if (..) return ..;`.
        "statement_block" | "program" => {
            let before = tree.children(up).take_while(|one| *one != way);
            let ifs = before.filter(|one| tree.is(*one, "if_statement"));
            ifs.filter_map(|one| {
                let then = tree
                    .child(one, "consequence")
                    .filter(|t| leaves(tree, *t))?;
                Some((tree.child(one, "condition")?, vec![then]))
            })
            .collect()
        }
        "switch_case" | "switch_default" => {
            let body = tree.parent(up);
            let value = tree.child(tree.parent(body), "value");
            let others = tree.children(body).filter(|one| *one != up).collect();
            value.map(|value| (value, others)).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// Whether code goes no further behind a statement.
fn leaves(tree: &Syntax<'_>, node: NodeId) -> bool {
    match tree.kind(node) {
        "return_statement" | "throw_statement" | "continue_statement" | "break_statement" => true,
        "statement_block" => tree
            .children(node)
            .last()
            .is_some_and(|last| last != node && leaves(tree, last)),
        _ => false,
    }
}

/// Whether a condition asks something of a field of `value`. `Some(true)`: for its version, or
/// whether it has a field.
fn asks(tree: &Syntax<'_>, condition: NodeId, value: &str) -> Option<bool> {
    let mut found = None;
    for node in tree.subtree(condition) {
        let is_value = |field| {
            tree.child(node, field)
                .is_some_and(|n| tree.text(n) == value)
        };
        match tree.kind(node) {
            "binary_expression" if is_value("right") => {
                let operator = tree.child(node, "operator").map(|o| tree.text(o));
                if operator == Some("in") {
                    return Some(true);
                }
            }
            "member_expression" if is_value("object") => {
                let name = tree
                    .child(node, "property")
                    .map_or("", |name| tree.text(name));
                let is_version = name == "v" || name.to_lowercase().contains("version");
                found = Some(is_version || found == Some(true));
            }
            _ => {}
        }
    }
    found
}

/// The fields of `value` that stand in a part of the code.
fn fields_of(tree: &Syntax<'_>, node: NodeId, value: &str) -> Vec<String> {
    let members = tree.subtree(node).filter(|one| {
        let object = tree.child(*one, "object");
        tree.is(*one, "member_expression") && object.is_some_and(|o| tree.text(o) == value)
    });
    let names = members.filter_map(|one| tree.child(one, "property"));
    names.map(|name| tree.text(name).to_string()).collect()
}
