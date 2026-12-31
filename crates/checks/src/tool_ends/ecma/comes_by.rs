//! Whether the code comes by a place whatever the call holds. Several tools share a function, and
//! what it asks for beside something else may be meant for another one.

use super::roles::{Role, Roles};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;

/// Enclosing expressions and statements looked at.
const MAX_UP: usize = 80;

/// Whether the function `owner` gets to `at` each time it runs, unless it gives up with an error
/// first. What only asks for the name of the tool is no question here. `picks`: the function is the
/// one that picks the tool, in a loop over the calls and with a `try` around each.
pub(super) fn comes_by(
    roles: &Roles<'_, '_>,
    module: &Module<'_>,
    at: At,
    owner: At,
    picks: bool,
) -> bool {
    let tree = &module.tree;
    let asks_name = |node: Option<NodeId>| {
        node.is_some_and(|node| {
            let mut parts = tree.subtree(node);
            parts.any(|node| matches!(roles.of(At { node, ..at }), Some(Role::Name)))
        })
    };
    let mut node = at.node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if up == node || node == owner.node {
            return true;
        }
        let field = tree.field(node);
        let is_open = match tree.kind(up) {
            "if_statement" | "ternary_expression" => {
                field == "condition" || asks_name(tree.child(up, "condition"))
            }
            "switch_case" | "switch_default" => {
                field == "value" || asks_name(tree.child(tree.parent(tree.parent(up)), "value"))
            }
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                field == "left" || !matches!(operator, "&&" | "||" | "??")
            }
            "for_statement" | "for_in_statement" | "while_statement" | "try_statement"
            | "catch_clause" => picks,
            "statement_block" => {
                let mut before = tree.children(up).take_while(|n| *n != node);
                before.all(|n| !may_leave(tree, n) || asks_name(tree.child(n, "condition")))
            }
            _ => true,
        };
        if !is_open {
            return false;
        }
        node = up;
    }
    false
}

/// Whether the statement may end the function without an error.
fn may_leave(tree: &Syntax<'_>, statement: NodeId) -> bool {
    let mut parts = tree.subtree_without(statement, is_function);
    parts.any(|node| tree.is(node, "return_statement"))
}
