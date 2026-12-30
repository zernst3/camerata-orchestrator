//! Whether JavaScript stops without a setting, as far as the place that reads it shows:
//! `if (!process.env.X) throw ..`, also after `const x = process.env.X`, and `assert(x)`.

use super::form::Need;
use super::loading::is_start;
use super::without::can_do_without;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::ends_shared::holds_word;

/// What happens without the setting that `node` reads.
pub(super) fn need(module: &Module<'_>, node: NodeId) -> Need {
    if can_do_without(module, node) {
        return Need::CanDoWithout;
    }
    match stop(module, node) {
        Some(at) if runs_at_start(module, at) => Need::ToStart,
        Some(_) => Need::Must,
        None => Need::Needed,
    }
}

/// Whether the code at `node` runs in any case when its file is loaded: it stands in no function, no
/// branch, no loop and no `try`.
pub(super) fn runs_at_start(module: &Module<'_>, node: NodeId) -> bool {
    is_reached(module, node, &|_| false)
}

/// Whether the `require` at `node` runs each time the program starts. `main` is the start.
pub(super) fn is_loaded_at_start(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    // `isAws && require("./aws")`.
    let mut inner = node;
    let mut up = tree.parent(inner);
    while up != inner && !is_function(tree.kind(up)) {
        if tree.is(up, "binary_expression") && tree.child(up, "right") == Some(inner) {
            return false;
        }
        (inner, up) = (up, tree.parent(up));
    }
    is_reached(module, node, &|function| {
        let name = tree.child(function, "name").map_or("", |n| tree.text(n));
        is_start(name)
    })
}

/// Whether the code at `node` runs in any case. `goes_on` says which functions do so.
fn is_reached(module: &Module<'_>, node: NodeId, goes_on: &dyn Fn(NodeId) -> bool) -> bool {
    let tree = &module.tree;
    let (mut node, mut up) = (node, tree.parent(node));
    while up != node {
        let may_be_left_out = matches!(
            tree.kind(up),
            "if_statement"
                | "for_statement"
                | "for_in_statement"
                | "while_statement"
                | "do_statement"
                | "try_statement"
                | "switch_statement"
                | "ternary_expression"
        );
        if may_be_left_out || (is_function(tree.kind(up)) && !goes_on(up)) {
            return false;
        }
        (node, up) = (up, tree.parent(up));
    }
    true
}

/// The statement that stops when what `node` reads is missing.
fn stop(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    if let Some(at) = asked(module, node) {
        return Some(at);
    }
    let mut value = node;
    loop {
        let up = tree.parent(value);
        match tree.kind(up) {
            "parenthesized_expression" | "as_expression" | "non_null_expression" if up != value => {
                value = up;
            }
            "variable_declarator" if tree.child(up, "value") == Some(value) => {
                let name = tree
                    .child(up, "name")
                    .filter(|n| tree.is(*n, "identifier"))?;
                let (word, from) = (tree.text(name), tree.span(up).1);
                let block = tree.parent(tree.parent(up));
                let after = tree.subtree_without(block, is_function);
                let mut after = after.filter(|n| tree.span(*n).0 > from);
                let is_it = |n: &NodeId| tree.is(*n, "identifier") && tree.text(*n) == word;
                return after.find_map(|n| is_it(&n).then(|| asked(module, n)).flatten());
            }
            _ => return None,
        }
    }
}

/// The `if (!x) throw` or `assert(x)` that asks for `node`.
fn asked(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let (mut node, mut is_not) = (node, false);
    loop {
        let up = tree.parent(node);
        if up == node {
            return None;
        }
        match tree.kind(up) {
            "parenthesized_expression" | "non_null_expression" => {}
            "unary_expression" if tree.text(up).starts_with('!') => is_not = !is_not,
            "binary_expression" => {
                let sign = tree.child(up, "operator").map_or("", |o| tree.text(o));
                let other = tree.child(up, "right").map_or("", |r| tree.text(r));
                match sign {
                    "||" if is_not => {}
                    "==" | "===" if matches!(other, "undefined" | "null" | "\"\"" | "''") => {
                        is_not = true;
                    }
                    _ => return None,
                }
            }
            "if_statement" if tree.child(up, "condition") == Some(node) && is_not => {
                let body = tree.child(up, "consequence")?;
                return ends(module, body).then_some(up);
            }
            "arguments" if !is_not => {
                let call = tree.parent(up);
                let callee = tree.child(call, "function").map_or("", |f| tree.text(f));
                let is_first = module.arguments(call).first() == Some(&node);
                let is_check = matches!(callee, "assert" | "assert.ok" | "invariant");
                return (is_first && is_check).then_some(call);
            }
            _ => return None,
        }
        node = up;
    }
}

/// Whether `body` throws or ends the program.
fn ends(module: &Module<'_>, body: NodeId) -> bool {
    let tree = &module.tree;
    let is_end = |node: NodeId| match tree.kind(node) {
        "throw_statement" => true,
        // `process.exit(0)` is an end without an error.
        "call_expression" => {
            tree.text(node).starts_with("process.exit(") && !holds_word(tree.text(node), "0", &[])
        }
        _ => false,
    };
    tree.subtree_without(body, is_function).any(is_end)
}
