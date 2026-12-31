//! Whether the code comes by a place whatever the call holds. Several tools share a function, and
//! what it asks for beside something else may be meant for another one.

use super::roles::{Role, Roles};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::is_function;

/// Enclosing expressions and statements looked at.
const MAX_UP: usize = 80;

/// Whether the function `owner` gets to `at` each time it runs, unless it gives up with an error
/// first. What only asks for the name of the tool is no question here. `picks`: the function is the
/// one that picks the tool, in a loop over the calls and with a `try` around each.
pub(super) fn comes_by(
    roles: &Roles<'_, '_>,
    tree: &Syntax<'_>,
    at: At,
    owner: At,
    picks: bool,
) -> bool {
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
            "if_statement" | "elif_clause" => {
                field == "condition" || asks_name(tree.child(up, "condition"))
            }
            "conditional_expression" => {
                let condition = tree.children(up).nth(1);
                condition == Some(node) || asks_name(condition)
            }
            "boolean_operator" => field == "left",
            "match_statement" => field == "subject" || asks_name(tree.child(up, "subject")),
            "for_statement" | "while_statement" | "try_statement" | "except_clause" => picks,
            "block" => {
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
