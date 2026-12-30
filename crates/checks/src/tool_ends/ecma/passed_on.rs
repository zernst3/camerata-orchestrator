//! A tool call that is handed, as it is, to a server of the Model Context Protocol:
//! `client.callTool({ name: block.name, arguments: block.input })`.

use super::objects::{members, object};
use super::roles::{Role, Roles};
use crate::client_server::syntax::{At, Program};
use crate::tool_ends::added::Added;

/// Expressions looked at around one place.
const MAX_UP: usize = 8;

/// Whether the name or the arguments at `at` go to such a server with nothing added to them.
pub(super) fn is_passed_on(program: &Program<'_>, roles: &Roles<'_, '_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let mut node = at.node;
    for _ in 0..MAX_UP {
        node = tree.parent(node);
        let callee = tree
            .child(node, "function")
            .map(|callee| module.bare(callee));
        let method = callee.and_then(|callee| tree.child(callee, "property"));
        if method.is_none_or(|method| tree.text(method) != "callTool") {
            continue;
        }
        let arguments = module.arguments(node);
        let message = arguments
            .first()
            .and_then(|first| object(program, here(*first)));
        let (name, given) = match (message, arguments.as_slice()) {
            (Some(message), _) => {
                let parts = members(program, message);
                (parts.get("name"), parts.get("arguments"))
            }
            (None, [name, given, ..]) => (Some(here(*name)), Some(here(*given))),
            _ => return false,
        };
        let is_name = name.is_some_and(|name| roles.of(name) == Some(Role::Name));
        let role = given.and_then(|given| roles.of(given));
        return is_name && role == Some(Role::Args(Added::default()));
    }
    false
}
