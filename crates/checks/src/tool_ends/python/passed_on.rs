//! A tool call that is handed, as it is, to a server of the Model Context Protocol:
//! `await session.call_tool(block.name, block.input)`.

use super::roles::{Role, Roles};
use crate::client_server::syntax::At;
use crate::extract::python_program::PythonProgram;

/// Expressions looked at around one place.
const MAX_UP: usize = 8;

/// Whether the name or the arguments at `at` go to such a server with nothing added to them.
pub(super) fn is_passed_on(program: &PythonProgram<'_>, roles: &Roles<'_, '_>, at: At) -> bool {
    let Some(tree) = program.tree(at.file) else {
        return false;
    };
    let mut call = at;
    for _ in 0..MAX_UP {
        call.node = tree.parent(call.node);
        let callee = program.child(call, "function");
        let method = callee.and_then(|callee| program.child(callee, "attribute"));
        if method.is_none_or(|method| program.source(method) != "call_tool") {
            continue;
        }
        let arguments = program.arguments(call);
        let part = |index: usize, key: &str| {
            let named = arguments.iter().find(|a| a.name == Some(key));
            let part = named.or_else(|| arguments.get(index).filter(|a| a.name.is_none()))?;
            let node = part.value;
            roles.of(At { node, ..call })
        };
        return part(0, "name") == Some(Role::Name) && part(1, "arguments") == Some(Role::args());
    }
    false
}
