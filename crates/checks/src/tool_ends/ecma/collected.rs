//! Names that are asked one by one, and what the code does with those that are missing:
//! `const missing = REQUIRED.filter((key) => !args[key]); if (missing.length) throw ..`.

use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;

/// A condition that says whether one of the names is missing, and whether it holds then.
pub(super) type Said = (NodeId, bool);

/// The conditions that say for all names what the one at `node` says for each, where that one is
/// what a function gives back for `filter`, `some`, `every` or `find`. `truth`: whether it holds
/// for a missing name.
pub(super) fn said_for_all(module: &Module<'_>, node: NodeId, truth: bool) -> Vec<Said> {
    said(module, node, truth).unwrap_or_default()
}

fn said(module: &Module<'_>, node: NodeId, truth: bool) -> Option<Vec<Said>> {
    let tree = &module.tree;
    let mut function = tree.parent(node);
    if tree.is(function, "return_statement") {
        let block = tree.parent(function);
        // Another way through it may answer something else.
        if tree.children(block).count() != 1 {
            return None;
        }
        function = tree.parent(block);
    } else if tree.field(node) != "body" {
        return None;
    }
    if !matches!(
        tree.kind(function),
        "arrow_function" | "function_expression" | "function"
    ) {
        return None;
    }
    let arguments = tree.parent(function);
    let call = tree.parent(arguments);
    if !tree.is(arguments, "arguments") || !tree.is(call, "call_expression") {
        return None;
    }
    let callee = tree.child(call, "function")?;
    let method = tree.text(tree.child(callee, "property")?);
    let is_list = method == "filter";
    let is_told = match method {
        "filter" | "some" | "find" => truth,
        "every" => !truth,
        _ => false,
    };
    if !is_told {
        return None;
    }
    let mut value = call;
    while matches!(
        tree.kind(tree.parent(value)),
        "parenthesized_expression" | "as_expression" | "non_null_expression"
    ) {
        value = tree.parent(value);
    }
    let up = tree.parent(value);
    let named = tree.is(up, "variable_declarator") && tree.field(value) == "value";
    let places = match named {
        true => {
            let name = tree
                .child(up, "name")
                .filter(|n| tree.is(*n, "identifier"))?;
            let key = module.key_of(tree.text(name), name)?;
            if !matches!(module.binding_at(key), Some(Binding::Value(_))) {
                return None;
            }
            module.places_of(key).to_vec()
        }
        false => vec![value],
    };
    let found = places.into_iter().filter_map(|place| match is_list {
        true => of_a_list(module, place),
        false => Some((place, truth)),
    });
    Some(found.collect())
}

/// What says that the list at `node` holds something: `missing.length`, `missing.length > 0`.
fn of_a_list(module: &Module<'_>, node: NodeId) -> Option<Said> {
    let tree = &module.tree;
    let length = tree.parent(node);
    let is_length = tree.field(node) == "object"
        && tree.child(length, "property").map(|p| tree.text(p)) == Some("length");
    if !is_length {
        return None;
    }
    let up = tree.parent(length);
    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
    let other = tree
        .child(up, "right")
        .filter(|_| tree.is(up, "binary_expression") && tree.field(length) == "left");
    match (operator, other.map_or("", |other| tree.text(other))) {
        (">" | "!==" | "!=", "0") | (">=", "1") => Some((up, true)),
        ("===" | "==", "0") | ("<", "1") => Some((up, false)),
        // `missing.length === 2` says nothing of one of them.
        ("===" | "==" | "!==" | "!=" | ">" | "<" | ">=" | "<=", _) => None,
        _ => Some((length, true)),
    }
}
