//! Helpers that look at a message before they send it: `if (!order.text) return;`. What one caller
//! gives may never be sent then, or under another name.

use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::message_ends::code::Code;

/// Whether `function` asks for something of its parameter, or what kind it is, in front of
/// `place`, where it gives the parameter on.
pub(super) fn is_looked_at(code: &Code<'_, '_>, place: At, function: At) -> bool {
    if place.file != function.file {
        return false;
    }
    let Some(module) = code.program.module(place.file) else {
        return false;
    };
    let tree = &module.tree;
    // The function that the name is a parameter of, and whether it is a part of one.
    let param = |node: NodeId| match module.binding(tree.text(node), node) {
        Some(Binding::Param(param)) if tree.is(node, "identifier") => {
            Some((param.function, !param.path.is_empty()))
        }
        _ => None,
    };
    let is_given = |name: &str| {
        let mut all = tree.subtree(place.node);
        all.any(|node| tree.text(node) == name)
    };
    let from = tree.span(place.node).0;
    let mut conditions = tree
        .subtree(function.node)
        .filter_map(|node| condition(module, node))
        .filter(|node| tree.span(*node).0 < from);
    conditions.any(|condition| {
        tree.subtree(condition).any(|node| {
            let Some((_, is_part)) = param(node).filter(|(of, _)| *of == function.node) else {
                return false;
            };
            let up = tree.parent(node);
            // `order.text`, `"text" in order`, `text` of `({ text, ...order })`
            let is_of_a_part =
                tree.child(up, "object") == Some(node) || is_part || operator(module, up) == "in";
            // `kind === "paid"`, `switch (kind)`
            let is_compared = tree.is(up, "switch_statement")
                || tree.is(tree.parent(up), "switch_statement")
                || matches!(operator(module, up), "===" | "!==" | "==" | "!=")
                    && tree.children(up).any(|side| tree.is(side, "string"));
            is_compared || is_of_a_part && (is_part || is_given(tree.text(node)))
        })
    })
}

fn operator<'s>(module: &Module<'s>, node: NodeId) -> &'s str {
    let tree = &module.tree;
    if !tree.is(node, "binary_expression") {
        return "";
    }
    tree.child(node, "operator").map_or("", |o| tree.text(o))
}

/// What decides whether something runs.
fn condition(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    match tree.kind(node) {
        "if_statement" | "ternary_expression" => tree.child(node, "condition"),
        "switch_statement" => tree.child(node, "value"),
        "binary_expression" if matches!(operator(module, node), "&&" | "||") => {
            tree.child(node, "left")
        }
        _ => None,
    }
}
