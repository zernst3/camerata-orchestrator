//! Places that never both run: `tool.uri ? remote(args) : local(args)`. What happens to a value in
//! one arm changes nothing in the other.

use crate::client_server::syntax::tree::{NodeId, Syntax};

/// Enclosing nodes looked at.
const MAX_UP: usize = 200;

/// Whether `one` and `other`, both in one function, stand in different arms of a condition, or one
/// of them comes after an `if` that holds the other and ends. `leaves`: whether a branch ends the
/// function or the round of the loop.
pub(super) fn are_apart(
    tree: &Syntax<'_>,
    one: NodeId,
    other: NodeId,
    leaves: impl Fn(NodeId) -> bool,
) -> bool {
    let others = way_up(tree, other);
    let ones = way_up(tree, one);
    // Below the first node that holds both.
    let Some(index) = ones.iter().position(|node| others.contains(node)) else {
        return false;
    };
    let around = ones[index];
    let Some(other_index) = others.iter().position(|node| *node == around) else {
        return false;
    };
    let (Some(at), Some(other_at)) = (index.checked_sub(1), other_index.checked_sub(1)) else {
        return false;
    };
    let (a, b) = (ones[at], others[other_at]);
    let ends = |branch: NodeId, way: &[NodeId]| {
        let then = tree.child(branch, "consequence");
        tree.is(branch, "if_statement")
            && then.is_some_and(|then| way.contains(&then) && leaves(then))
    };
    let is_condition = |node: NodeId, way: &[NodeId]| {
        let of_elif = tree
            .child(node, "condition")
            .filter(|_| tree.is(node, "elif_clause"));
        tree.field(node) == "condition" || of_elif.is_some_and(|asked| way.contains(&asked))
    };
    match tree.kind(around) {
        "if_statement" | "ternary_expression" => {
            !is_condition(a, &ones) && !is_condition(b, &others)
        }
        // `remote(args) if tool.uri else local(args)`.
        "conditional_expression" => tree
            .children(around)
            .nth(1)
            .is_none_or(|c| c != a && c != b),
        "statement_block" | "program" | "block" | "module" => {
            let first = tree.children(around).find(|node| *node == a || *node == b);
            match first == Some(a) {
                true => ends(a, &ones),
                false => ends(b, &others),
            }
        }
        _ => false,
    }
}

/// The node and everything around it, from the inside out.
fn way_up(tree: &Syntax<'_>, node: NodeId) -> Vec<NodeId> {
    let mut found = vec![node];
    let mut node = node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if up == node {
            break;
        }
        found.push(up);
        node = up;
    }
    found
}
