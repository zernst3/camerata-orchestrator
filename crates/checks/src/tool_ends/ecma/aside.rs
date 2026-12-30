//! Tool calls that are put aside in a list and run later: `later.push(call)`, and then
//! `later.map(run)`.

use std::collections::HashMap;

use super::roles::{Role, Roles};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

/// Functions of the repository that a list gives its items to one by one: `calls.map(run)`.
#[derive(Default)]
pub(super) struct Lists {
    calls: HashMap<At, Vec<At>>,
    functions: HashMap<At, At>,
}

impl Lists {
    pub(super) fn read(program: &Program<'_>) -> Self {
        let mut found = Lists::default();
        for (file, module) in program.files() {
            for node in &module.calls {
                let call = At { file, node: *node };
                let Some(function) = given_function(program, module, call) else {
                    continue;
                };
                found.calls.entry(function).or_default().push(call);
                found.functions.insert(call, function);
            }
        }
        found
    }

    /// The calls whose list gives its items to `function`.
    pub(super) fn of(&self, function: At) -> &[At] {
        self.calls.get(&function).map_or(&[], Vec::as_slice)
    }

    pub(super) fn function(&self, call: At) -> Option<At> {
        self.functions.get(&call).copied()
    }
}

/// The function that `list.map(run)` gives by its name. One that is written there is seen where it
/// stands.
fn given_function(program: &Program<'_>, module: &Module<'_>, call: At) -> Option<At> {
    let tree = &module.tree;
    let callee = tree.child(call.node, "function")?;
    let method = tree.text(tree.child(callee, "property")?);
    if !matches!(method, "map" | "forEach" | "flatMap") {
        return None;
    }
    let first = *module.arguments(call.node).first()?;
    if !matches!(tree.kind(first), "identifier" | "member_expression") {
        return None;
    }
    match program.value(At {
        node: first,
        ..call
    }) {
        Value::Code(code) if is_function(program.kind(code)) => Some(code),
        _ => None,
    }
}

/// The list that `call` goes through: `later` in `later.map(run)`.
pub(super) fn list_of(module: &Module<'_>, call: At) -> Option<At> {
    let callee = module.tree.child(call.node, "function")?;
    let node = module.tree.child(callee, "object")?;
    Some(At { node, ..call })
}

/// Whether all that goes into the empty list `list` with the name `key` is a tool call.
pub(super) fn keeps_calls<'s>(
    roles: &Roles<'_, 's>,
    module: &Module<'s>,
    key: (NodeId, &'s str),
    list: At,
) -> bool {
    let tree = &module.tree;
    if !tree.is(list.node, "array") || tree.children(list.node).next().is_some() {
        return false;
    }
    let pushed = module.places_of(key).iter().filter_map(|place| {
        let member = tree.parent(*place);
        let call = tree.parent(member);
        let is_push = tree.is(member, "member_expression")
            && tree.child(member, "object") == Some(*place)
            && matches!(
                tree.text(tree.child(member, "property")?),
                "push" | "unshift"
            )
            && tree.child(call, "function") == Some(member);
        is_push.then(|| module.arguments(call))
    });
    let mut pushed = pushed.flatten().peekable();
    pushed.peek().is_some() && pushed.all(|node| roles.of(At { node, ..list }) == Some(Role::Call))
}
