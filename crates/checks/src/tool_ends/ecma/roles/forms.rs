//! The arguments of a tool call in another form: checked for a list, copied, or given back.

use super::Role;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::tool_ends::added::Added;
use crate::tool_ends::order::Before;

/// Nodes looked at around a name.
const MAX_UP: usize = 40;

/// Whether the name at `node` stands where the code knows it for a list:
/// `if (Array.isArray(name)) return name`.
pub(super) fn is_a_list(tree: &Syntax<'_>, node: NodeId) -> bool {
    let name = tree.text(node);
    let mut node = node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            return false;
        }
        if tree.field(node) == "consequence" {
            let asked = tree
                .child(up, "condition")
                .map_or("", |asked| tree.text(asked));
            let asked = asked.trim_matches(['(', ')']);
            if asked.strip_prefix("Array.isArray(") == Some(name) {
                return true;
            }
        }
        node = up;
    }
    false
}

/// `value` in `Object.entries(value)`.
pub(super) fn entries_of(module: &Module<'_>, at: At) -> Option<At> {
    let tree = &module.tree;
    let call = module.bare(at.node);
    let callee = tree.child(call, "function")?;
    let node = *module.arguments(call).first()?;
    (tree.text(callee) == "Object.entries").then_some(At { node, ..at })
}

/// What a function gives back that gives back one of these. The text of the arguments beside them
/// parsed is one that was parsed before.
pub(super) fn returned<'s>(roles: impl Iterator<Item = Role<'s>>) -> Option<Role<'s>> {
    roles.reduce(|one, other| match (one, other) {
        (Role::Raw, Role::Args(added)) | (Role::Args(added), Role::Raw) => Role::Args(added),
        // What one way sets may be there.
        (Role::Args(added), Role::Args(more)) => Role::Args(Added::of_values(&[
            (Before::Maybe, added),
            (Before::Maybe, more),
        ])),
        (one, _) => one,
    })
}
