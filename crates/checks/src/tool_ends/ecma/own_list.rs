//! `for (const key of schema.required) if (!(key in args)) ..`: the code asks for the fields that a
//! description lists, whichever they are. That says nothing about a field it lacks.

use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::plain_key;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program};

/// Names that stand for one another.
const MAX_STEPS: usize = 6;
/// The key under which a JSON schema lists them.
const REQUIRED: &str = "required";

/// Whether the name at `key` goes through the `required` list of a schema.
pub(super) fn is_of_the_description(program: &Program<'_>, key: At) -> bool {
    let Some(module) = program.module(key.file) else {
        return false;
    };
    gone_through(module, key.node).is_some_and(|list| is_required(module, list, MAX_STEPS))
}

/// The list in `for (const key of list)` and `list.filter((key) => ..)`.
fn gone_through(module: &Module<'_>, key: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let name = module.key_of(tree.text(key), key)?;
    match module.binding_at(name)? {
        Binding::Param(param) if param.path.is_empty() && param.index == 0 => {
            let arguments = tree.parent(param.function);
            let callee = tree.child(tree.parent(arguments), "function")?;
            tree.child(callee, "object")
        }
        Binding::Other if tree.is(name.0, "for_in_statement") => {
            let is_of = tree.child(name.0, "operator").map(|o| tree.text(o)) == Some("of");
            tree.child(name.0, "right").filter(|_| is_of)
        }
        _ => None,
    }
}

fn is_required(module: &Module<'_>, list: NodeId, left: usize) -> bool {
    let Some(left) = left.checked_sub(1) else {
        return false;
    };
    let tree = &module.tree;
    let node = module.bare(list);
    let is_it = |field: &str| {
        let key = tree.child(node, field).map(|key| plain_key(tree.text(key)));
        key == Some(REQUIRED)
    };
    match tree.kind(node) {
        "member_expression" => is_it("property"),
        "subscript_expression" => is_it("index"),
        // `schema.required ?? []`
        "binary_expression" => {
            let operator = tree.child(node, "operator").map(|o| tree.text(o));
            matches!(operator, Some("??" | "||"))
                && tree
                    .child(node, "left")
                    .is_some_and(|list| is_required(module, list, left))
        }
        "identifier" => {
            let key = module.key_of(tree.text(node), node);
            match key.and_then(|key| module.binding_at(key)) {
                Some(Binding::Value(value)) => is_required(module, *value, left),
                Some(Binding::Taken { path, .. }) => path.last() == Some(&REQUIRED),
                _ => false,
            }
        }
        _ => false,
    }
}
